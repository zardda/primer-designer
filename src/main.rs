use anyhow::{bail, Result};
use clap::{Parser, Subcommand, ValueEnum};
use primer_designer::config::Config;
use primer_designer::desktop::run_desktop_app;
use primer_designer::engine::{design_many, meta, split_gids};
use primer_designer::export::{export_ko_csv, export_ko_xlsx, export_mut_csv, export_mut_xlsx};
use primer_designer::genome::GenomeDataset;
use primer_designer::mut_primer::{design_mutations, render_mut};
use primer_designer::registry::GenomeRegistry;
use primer_designer::report::render_text;
use primer_designer::server::{run_server, AppState};
use primer_designer::thermo::{ThermoBackend, ThermoCalc};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, RwLock};

#[derive(Clone, Copy, ValueEnum)]
enum BackendArg {
    Primer3,
    Pure,
}

impl From<BackendArg> for ThermoBackend {
    fn from(b: BackendArg) -> Self {
        match b {
            BackendArg::Primer3 => ThermoBackend::Primer3,
            BackendArg::Pure => ThermoBackend::Pure,
        }
    }
}

#[derive(Clone, Copy, ValueEnum)]
enum ExportFormat {
    Csv,
    Xlsx,
}

#[derive(Parser)]
#[command(name = "primer-designer", version = "3.0", about = "敲除引物 (1F–8R) 与回补点突变引物设计工具 (Rust 版)")]
struct Cli {
    /// 数据目录（默认自动检测当前目录或可执行文件所在目录）
    #[arg(long, global = true)]
    data_dir: Option<PathBuf>,

    /// 热力学计算后端
    #[arg(long, value_enum, default_value_t = BackendArg::Primer3, global = true)]
    backend: BackendArg,

    #[command(subcommand)]
    command: Option<Commands>,
}

#[derive(Subcommand)]
enum Commands {
    /// 启动独立桌面窗口应用（默认命令）
    App {
        /// 临时指定基因组 FASTA 文件（可配合 --annotation 使用）
        #[arg(long)]
        genome: Option<PathBuf>,
        /// 临时指定注释 GFF3/GTF 文件
        #[arg(long)]
        annotation: Option<PathBuf>,
        /// 指定已注册的基因组配置 ID
        #[arg(long)]
        genome_id: Option<String>,
    },
    /// 启动本地 Web 浏览器服务模式
    Serve {
        #[arg(long, default_value = "127.0.0.1")]
        host: String,
        #[arg(long, default_value_t = 0)]
        port: u16,
        #[arg(long)]
        no_browser: bool,
        /// 临时指定基因组 FASTA 文件（可配合 --annotation 使用）
        #[arg(long)]
        genome: Option<PathBuf>,
        /// 临时指定注释 GFF3/GTF 文件
        #[arg(long)]
        annotation: Option<PathBuf>,
        /// 指定已注册的基因组配置 ID
        #[arg(long)]
        genome_id: Option<String>,
    },
    /// 命令行批量设计敲除引物 (1F–8R)
    Design {
        #[arg(long)]
        marker: Option<String>,
        #[arg(long, default_value = "")]
        ignore: String,
        #[arg(long)]
        genome: Option<PathBuf>,
        #[arg(long)]
        annotation: Option<PathBuf>,
        #[arg(long)]
        genome_id: Option<String>,
        #[arg(long)]
        out: Option<PathBuf>,
        #[arg(long, value_enum, default_value_t = ExportFormat::Csv)]
        format: ExportFormat,
        #[arg(required = true)]
        genes: Vec<String>,
    },
    /// 命令行设计回补点突变引物 (Mut-F / Mut-R)
    Mutate {
        #[arg(long)]
        gene: String,
        #[arg(long)]
        muts: String,
        #[arg(long)]
        tx: Option<String>,
        #[arg(long)]
        genome: Option<PathBuf>,
        #[arg(long)]
        annotation: Option<PathBuf>,
        #[arg(long)]
        genome_id: Option<String>,
        #[arg(long)]
        out: Option<PathBuf>,
        #[arg(long, value_enum, default_value_t = ExportFormat::Csv)]
        format: ExportFormat,
    },
    /// 管理自定义基因组与注释文件配置
    Genomes {
        #[command(subcommand)]
        action: GenomeCmd,
    },
}

#[derive(Subcommand)]
enum GenomeCmd {
    /// 列出已注册的基因组配置
    List,
    /// 添加自定义基因组与注释文件
    Add {
        #[arg(long)]
        name: String,
        #[arg(long)]
        genome: PathBuf,
        #[arg(long)]
        annotation: PathBuf,
        #[arg(long, default_value = "")]
        description: String,
        /// 复制文件到工具目录 data/custom/
        #[arg(long)]
        copy: bool,
        /// 添加后立即设为默认活动基因组
        #[arg(long)]
        activate: bool,
    },
    /// 切换默认活动基因组
    Select { id: String },
    /// 删除自定义基因组配置（内置默认不可删）
    Remove { id: String },
}

fn resolve_app_dir(opt: Option<PathBuf>) -> PathBuf {
    if let Some(d) = opt {
        return d;
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(parent) = exe.parent() {
            if parent.join("data").is_dir() {
                return parent.to_path_buf();
            }
            // macOS .app bundle: Contents/MacOS/<exe> -> Contents/Resources/data
            if let Some(contents) = parent.parent() {
                let resources = contents.join("Resources");
                if resources.join("data").is_dir() {
                    return resources;
                }
            }
        }
    }
    if let Ok(cwd) = std::env::current_dir() {
        if cwd.join("data").is_dir() || cwd.join("config.json").is_file() {
            return cwd;
        }
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(parent) = exe.parent() {
            return parent.to_path_buf();
        }
    }
    PathBuf::from(".")
}

fn load_target_dataset(
    app_dir: &Path,
    genome: Option<&PathBuf>,
    annotation: Option<&PathBuf>,
    genome_id: Option<&str>,
) -> Result<(Option<primer_designer::registry::GenomeProfile>, Arc<GenomeDataset>)> {
    match (genome, annotation) {
        (Some(fa), Some(ann)) => {
            let ds = Arc::new(GenomeDataset::load(fa, ann)?);
            let prof = primer_designer::registry::GenomeProfile {
                id: "cli-custom".to_string(),
                name: fa
                    .file_name()
                    .map(|s| s.to_string_lossy().into_owned())
                    .unwrap_or_else(|| "custom".to_string()),
                description: "CLI temporary genome".to_string(),
                genome_path: fa.to_string_lossy().into_owned(),
                annotation_path: ann.to_string_lossy().into_owned(),
                is_builtin: false,
                managed: false,
                created_at: String::new(),
                stats: Some(ds.stats.clone()),
            };
            Ok((Some(prof), ds))
        }
        (Some(_), None) | (None, Some(_)) => {
            bail!("使用自定义文件时必须同时指定 --genome 和 --annotation");
        }
        (None, None) => {
            let mut reg = GenomeRegistry::open(app_dir)?;
            let (prof, ds) = if let Some(id) = genome_id {
                reg.load_by_id(id)?
            } else {
                reg.active_dataset()?
            };
            Ok((Some(prof), ds))
        }
    }
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    let app_dir = resolve_app_dir(cli.data_dir);
    let cfg = Arc::new(Config::load_from_dir(&app_dir)?);
    let thermo = Arc::new(ThermoCalc::new(cli.backend.into()));

    let cmd = cli.command.unwrap_or(Commands::App {
        genome: None,
        annotation: None,
        genome_id: None,
    });

    match cmd {
        Commands::App {
            genome,
            annotation,
            genome_id,
        } => {
            let mut reg = GenomeRegistry::open(&app_dir)?;
            if let (Some(fa), Some(ann)) = (&genome, &annotation) {
                let name = fa
                    .file_stem()
                    .map(|s| s.to_string_lossy().into_owned())
                    .unwrap_or_else(|| "CLI-Custom".to_string());
                let _ = reg.add_local(&name, "CLI 传入", fa, ann, false, true)?;
            } else if genome.is_some() || annotation.is_some() {
                bail!("使用自定义文件时必须同时指定 --genome 和 --annotation");
            } else if let Some(id) = genome_id {
                let _ = reg.select(&id)?;
            }
            run_desktop_app(app_dir, cfg, thermo, reg)?;
        }
        Commands::Serve {
            host,
            port,
            no_browser,
            genome,
            annotation,
            genome_id,
        } => {
            let mut reg = GenomeRegistry::open(&app_dir)?;
            if let (Some(fa), Some(ann)) = (&genome, &annotation) {
                let name = fa
                    .file_stem()
                    .map(|s| s.to_string_lossy().into_owned())
                    .unwrap_or_else(|| "CLI-Custom".to_string());
                let _ = reg.add_local(&name, "CLI 传入", fa, ann, false, true)?;
            } else if genome.is_some() || annotation.is_some() {
                bail!("使用自定义文件时必须同时指定 --genome 和 --annotation");
            } else if let Some(id) = genome_id {
                let _ = reg.select(&id)?;
            }
            let state = AppState {
                app_dir,
                cfg,
                thermo,
                registry: Arc::new(RwLock::new(reg)),
                last_ko: Arc::new(Mutex::new(None)),
                last_mut: Arc::new(Mutex::new(None)),
                quit_hook: None,
                main_thread_exec: None,
            };
            let rt = tokio::runtime::Builder::new_multi_thread()
                .enable_all()
                .build()?;
            rt.block_on(run_server(state, &host, port, no_browser))?;
        }
        Commands::Design {
            marker,
            ignore,
            genome,
            annotation,
            genome_id,
            out,
            format,
            genes,
        } => {
            let gids: Vec<String> = genes
                .iter()
                .flat_map(|s| split_gids(s))
                .collect();
            if gids.is_empty() {
                bail!("请至少输入一个基因号");
            }
            let (prof, ds) =
                load_target_dataset(&app_dir, genome.as_ref(), annotation.as_ref(), genome_id.as_deref())?;
            eprintln!(
                "载入完成：{} 条染色体，{} 个基因（后端：{} {}）",
                ds.stats.chrom_count,
                ds.stats.gene_count,
                thermo.backend().model_name(),
                thermo.backend().version()
            );
            let mk = marker.as_deref().unwrap_or(&cfg.marker);
            let results = design_many(&ds, &cfg, &thermo, &gids, Some(mk), &ignore)?;
            for r in &results {
                print!("{}", render_text(r));
            }
            let out_path = out.unwrap_or_else(|| {
                let joined = results
                    .iter()
                    .map(|r| r.gene())
                    .collect::<Vec<_>>()
                    .join("_");
                let stem: String = joined.chars().take(60).collect();
                let ext = match format {
                    ExportFormat::Csv => "csv",
                    ExportFormat::Xlsx => "xlsx",
                };
                PathBuf::from(format!("{}_引物_{}.{}", stem, mk, ext))
            });
            let bytes = match format {
                ExportFormat::Csv => export_ko_csv(&results)?,
                ExportFormat::Xlsx => {
                    let m = meta(&cfg, &thermo, prof.as_ref());
                    export_ko_xlsx(&results, &m)?
                }
            };
            fs::write(&out_path, bytes)?;
            println!("已导出：{}", out_path.display());
        }
        Commands::Mutate {
            gene,
            muts,
            tx,
            genome,
            annotation,
            genome_id,
            out,
            format,
        } => {
            let (_prof, ds) =
                load_target_dataset(&app_dir, genome.as_ref(), annotation.as_ref(), genome_id.as_deref())?;
            let res = design_mutations(
                &ds,
                &cfg,
                &thermo,
                &gene,
                &muts,
                tx.as_deref(),
                None,
            )?;
            print!("{}", render_mut(&res));
            if let Some(p) = out {
                let bytes = match format {
                    ExportFormat::Csv => export_mut_csv(&res)?,
                    ExportFormat::Xlsx => export_mut_xlsx(&res)?,
                };
                fs::write(&p, bytes)?;
                println!("已导出：{}", p.display());
            }
        }
        Commands::Genomes { action } => {
            let mut reg = GenomeRegistry::open(&app_dir)?;
            match action {
                GenomeCmd::List => {
                    let (active_id, list) = reg.list_profiles();
                    println!("已注册基因组配置（* 为当前默认）：");
                    for p in list {
                        let mark = if p.id == active_id { "*" } else { " " };
                        let st = p
                            .stats
                            .as_ref()
                            .map(|s| format!("{} contigs, {} genes, {}", s.chrom_count, s.gene_count, s.format))
                            .unwrap_or_else(|| "未预载".to_string());
                        println!("  {} {:18} {} [{}]", mark, p.id, p.name, st);
                    }
                }
                GenomeCmd::Add {
                    name,
                    genome,
                    annotation,
                    description,
                    copy,
                    activate,
                } => {
                    let (p, _ds) = reg.add_local(
                        &name,
                        &description,
                        &genome,
                        &annotation,
                        copy,
                        activate,
                    )?;
                    let st = p.stats.unwrap();
                    println!(
                        "已添加基因组：id={}  名称={}  ({} contigs, {} genes, {})",
                        p.id, p.name, st.chrom_count, st.gene_count, st.format
                    );
                }
                GenomeCmd::Select { id } => {
                    let (p, _ds) = reg.select(&id)?;
                    println!("已切换默认基因组为：{} ({})", p.id, p.name);
                }
                GenomeCmd::Remove { id } => {
                    let active = reg.delete(&id)?;
                    println!("已删除基因组：{}（当前默认：{}）", id, active);
                }
            }
        }
    }
    Ok(())
}

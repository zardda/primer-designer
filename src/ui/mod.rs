pub mod fonts;
pub mod genome_modal;
pub mod ko_tab;
pub mod mut_tab;
pub mod theme;

use crate::config::{Config, MarkerInfo, WHEATSCAB_URL};
use crate::engine::{design_many, meta, split_gids, DesignOutcome, MetaInfo};
use crate::export::{export_ko_csv, export_ko_xlsx, export_mut_csv, export_mut_xlsx};
use crate::genome::LncInfo;
use crate::mut_primer::{design_mutations, list_cds_transcripts, MutResult, TxSummary};
use crate::registry::{GenomeProfile, GenomeRegistry};
use crate::thermo::ThermoCalc;
use genome_modal::{fmt_profile_stat, GenomeAction, GenomeModalState};
use ko_tab::{KoAction, KoCardState, KoTabState};
use mut_tab::{MutAction, MutCardState, MutTabState};
use std::path::PathBuf;
use std::sync::{mpsc, Arc, RwLock};
use std::time::{Duration, Instant};

const SVG_PREVIEW_SCALE: f32 = 2.0;
const SVG_EXPORT_PNG_SCALE: f32 = 3.0;

#[derive(Clone, Copy, PartialEq, Eq)]
enum ActiveTab {
    Ko,
    Mut,
}

enum BgEvent {
    KoNeedLnc {
        hits: Vec<LncInfo>,
        url: String,
        gids: String,
        ignore_tx: String,
    },
    KoDone {
        cards: Vec<KoCardState>,
        outcomes: Vec<DesignOutcome>,
        meta: MetaInfo,
        elapsed_s: f64,
    },
    KoErr(String),

    MutTxLoaded {
        gene: String,
        tx_list: Vec<TxSummary>,
    },
    MutDone {
        result: MutResult,
        svg_rgba: Option<(u32, u32, Vec<u8>)>,
        meta: MetaInfo,
        elapsed_s: f64,
    },
    MutErr(String),

    GenomeSwitched {
        profile: GenomeProfile,
        active_id: String,
        profiles: Vec<GenomeProfile>,
        meta: MetaInfo,
    },
    GenomeAdded {
        profile: GenomeProfile,
        active_id: String,
        profiles: Vec<GenomeProfile>,
        meta: MetaInfo,
        activated: bool,
    },
    GenomeDeleted {
        name: String,
        active_id: String,
        profiles: Vec<GenomeProfile>,
        meta: MetaInfo,
    },
    GenomeErr(String),

    Toast {
        msg: String,
        is_err: bool,
    },
}

struct ToastState {
    msg: String,
    is_err: bool,
    until: Instant,
}

struct ZoomModalState {
    title: String,
    texture: egui::TextureHandle,
}

pub struct PrimerApp {
    cfg: Arc<Config>,
    thermo: Arc<ThermoCalc>,
    registry: Arc<RwLock<GenomeRegistry>>,
    markers: Vec<MarkerInfo>,
    active_id: String,
    profiles: Vec<GenomeProfile>,
    meta: MetaInfo,

    last_ko: Option<Vec<DesignOutcome>>,
    last_mut: Option<MutResult>,

    active_tab: ActiveTab,
    ko_tab: KoTabState,
    mut_tab: MutTabState,
    genome_modal: GenomeModalState,

    dark_mode: bool,
    confirm_quit: bool,
    zoom_modal: Option<ZoomModalState>,
    toast: Option<ToastState>,

    tx: mpsc::Sender<BgEvent>,
    rx: mpsc::Receiver<BgEvent>,
}

impl PrimerApp {
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        cfg: Arc<Config>,
        thermo: Arc<ThermoCalc>,
        reg: GenomeRegistry,
    ) -> Self {
        fonts::install_cjk_fonts(&cc.egui_ctx);
        theme::apply_theme(&cc.egui_ctx, false);

        let (active_id, profiles) = reg.list_profiles();
        let active_prof = profiles.iter().find(|p| p.id == active_id).cloned();
        let meta_info = meta(&cfg, &thermo, active_prof.as_ref());
        let markers = cfg.marker_list_json();
        let (tx, rx) = mpsc::channel();

        Self {
            cfg,
            thermo,
            registry: Arc::new(RwLock::new(reg)),
            markers,
            active_id,
            profiles,
            meta: meta_info,
            last_ko: None,
            last_mut: None,
            active_tab: ActiveTab::Ko,
            ko_tab: KoTabState::default(),
            mut_tab: MutTabState::default(),
            genome_modal: GenomeModalState::default(),
            dark_mode: false,
            confirm_quit: false,
            zoom_modal: None,
            toast: None,
            tx,
            rx,
        }
    }

    fn show_toast(&mut self, msg: impl Into<String>, is_err: bool) {
        self.toast = Some(ToastState {
            msg: msg.into(),
            is_err,
            until: Instant::now() + Duration::from_millis(2500),
        });
    }

    fn active_profile(&self) -> Option<&GenomeProfile> {
        self.profiles.iter().find(|p| p.id == self.active_id)
    }

    fn sample_genes(&self) -> Vec<String> {
        self.active_profile()
            .and_then(|p| p.stats.as_ref())
            .map(|s| s.sample_genes.clone())
            .unwrap_or_default()
    }

    fn clear_for_genome_switch(&mut self) {
        self.last_ko = None;
        self.last_mut = None;
        self.ko_tab.clear_results();
        self.mut_tab.clear_results();
    }

    fn process_events(&mut self) {
        while let Ok(ev) = self.rx.try_recv() {
            match ev {
                BgEvent::KoNeedLnc {
                    hits,
                    url,
                    gids,
                    ignore_tx,
                } => {
                    self.ko_tab.busy = false;
                    self.ko_tab.status = "检测到 lncRNA 标记转录本/异构体，请在弹窗中确认。".to_string();
                    self.ko_tab.lnc_modal.show_hits(hits, url, gids, &ignore_tx);
                }
                BgEvent::KoDone {
                    cards,
                    outcomes,
                    meta,
                    elapsed_s,
                } => {
                    self.ko_tab.busy = false;
                    let total = cards.len();
                    let ok_n = cards.iter().filter(|c| !c.failed && !c.miss).count();
                    self.ko_tab.cards = cards;
                    self.meta = meta;
                    self.last_ko = if ok_n > 0 { Some(outcomes) } else { None };
                    if total == 0 {
                        self.ko_tab.status = "没有可显示的基因".to_string();
                    } else {
                        self.ko_tab.status = format!(
                            "完成：{} 个基因，成功 {} 个，用时 {:.1} 秒",
                            total, ok_n, elapsed_s
                        );
                    }
                }
                BgEvent::KoErr(msg) => {
                    self.ko_tab.busy = false;
                    self.ko_tab.status = format!("出错了：{}", msg);
                    self.show_toast(msg, true);
                }
                BgEvent::MutTxLoaded { gene, tx_list } => {
                    self.mut_tab.last_loaded_gene = gene;
                    self.mut_tab.set_tx_list(tx_list, "");
                }
                BgEvent::MutDone {
                    result,
                    svg_rgba,
                    meta,
                    elapsed_s,
                } => {
                    self.mut_tab.busy = false;
                    self.mut_tab.set_tx_list(result.tx_list.clone(), &result.tx);
                    self.mut_tab.last_loaded_gene = result.gene.clone();
                    self.mut_tab.status = format!(
                        "完成：{}（{}），生成 {} 对点突变引物，用时 {:.1} 秒",
                        result.gene,
                        result.tx,
                        result.items.len(),
                        elapsed_s
                    );
                    self.last_mut = Some(result.clone());
                    self.mut_tab.card = Some(MutCardState {
                        result,
                        svg_rgba,
                        texture: None,
                    });
                    self.meta = meta;
                }
                BgEvent::MutErr(msg) => {
                    self.mut_tab.busy = false;
                    self.mut_tab.status = format!("出错了：{}", msg);
                    self.show_toast(msg, true);
                }
                BgEvent::GenomeSwitched {
                    profile,
                    active_id,
                    profiles,
                    meta,
                } => {
                    self.genome_modal.busy = false;
                    self.clear_for_genome_switch();
                    self.active_id = active_id;
                    self.profiles = profiles;
                    self.meta = meta;
                    let msg = format!("已切换到基因组：{}", profile.name);
                    self.ko_tab.status = msg.clone();
                    self.genome_modal.set_msg(msg, false);
                    self.show_toast("已切换基因组", false);
                }
                BgEvent::GenomeAdded {
                    profile,
                    active_id,
                    profiles,
                    meta,
                    activated,
                } => {
                    self.genome_modal.busy = false;
                    if activated {
                        self.clear_for_genome_switch();
                    }
                    self.active_id = active_id;
                    self.profiles = profiles;
                    self.meta = meta;
                    self.genome_modal.clear_form();
                    self.genome_modal.set_msg(
                        format!("添加成功：{}（{}）", profile.name, fmt_profile_stat(&profile)),
                        false,
                    );
                    self.show_toast("自定义基因组已添加", false);
                }
                BgEvent::GenomeDeleted {
                    name,
                    active_id,
                    profiles,
                    meta,
                } => {
                    self.genome_modal.busy = false;
                    self.clear_for_genome_switch();
                    self.active_id = active_id;
                    self.profiles = profiles;
                    self.meta = meta;
                    self.genome_modal
                        .set_msg(format!("已删除基因组：{}", name), false);
                    self.show_toast("已删除基因组", false);
                }
                BgEvent::GenomeErr(msg) => {
                    self.genome_modal.busy = false;
                    self.genome_modal.set_msg(msg.clone(), true);
                    self.show_toast(msg, true);
                }
                BgEvent::Toast { msg, is_err } => {
                    self.show_toast(msg, is_err);
                }
            }
        }
    }

    fn spawn_ko_design(
        &mut self,
        ctx: &egui::Context,
        gids_raw: String,
        prompt_lnc: bool,
        ignore_tx: String,
    ) {
        let gids = split_gids(&gids_raw);
        if gids.is_empty() {
            self.ko_tab.status = "请先输入基因号".to_string();
            return;
        }
        let marker = self.ko_tab.selected_marker.trim().to_string();
        if !self.cfg.markers.contains_key(&marker) {
            self.ko_tab.status = "请先选择筛选标记盒".to_string();
            return;
        }

        self.ko_tab.busy = true;
        self.ko_tab.status = "正在载入并设计，请稍候…（首次载入基因组需数秒）".to_string();

        let tx = self.tx.clone();
        let ctx = ctx.clone();
        let reg = self.registry.clone();
        let cfg = self.cfg.clone();
        let thermo = self.thermo.clone();

        std::thread::spawn(move || {
            let t0 = Instant::now();
            let loaded = {
                let mut guard = reg.write().unwrap();
                guard.active_dataset()
            };
            let (profile, ds) = match loaded {
                Ok(pair) => pair,
                Err(e) => {
                    let _ = tx.send(BgEvent::KoErr(e.to_string()));
                    ctx.request_repaint();
                    return;
                }
            };

            if prompt_lnc {
                let hits = ds.inspect_lnc(&gids, &ignore_tx);
                if !hits.is_empty() {
                    let _ = tx.send(BgEvent::KoNeedLnc {
                        hits,
                        url: WHEATSCAB_URL.to_string(),
                        gids: gids_raw,
                        ignore_tx,
                    });
                    ctx.request_repaint();
                    return;
                }
            }

            match design_many(&ds, &cfg, &thermo, &gids, Some(&marker), &ignore_tx) {
                Ok(outcomes) => {
                    let mut cards = Vec::with_capacity(outcomes.len());
                    for o in &outcomes {
                        let mut c = KoCardState::from_outcome(o.clone());
                        if !c.svg.is_empty() {
                            c.svg_rgba = fonts::render_svg_to_rgba(&c.svg, SVG_PREVIEW_SCALE).ok();
                        }
                        cards.push(c);
                    }
                    let m = meta(&cfg, &thermo, Some(&profile));
                    let _ = tx.send(BgEvent::KoDone {
                        cards,
                        outcomes,
                        meta: m,
                        elapsed_s: t0.elapsed().as_secs_f64(),
                    });
                }
                Err(e) => {
                    let _ = tx.send(BgEvent::KoErr(e.to_string()));
                }
            }
            ctx.request_repaint();
        });
    }

    fn spawn_load_mut_tx(&self, ctx: &egui::Context, gid_raw: String) {
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        let reg = self.registry.clone();
        std::thread::spawn(move || {
            let loaded = {
                let mut guard = reg.write().unwrap();
                guard.active_dataset()
            };
            if let Ok((_p, ds)) = loaded {
                if let Some(gid) = ds.resolve(&gid_raw) {
                    let list = list_cds_transcripts(&ds.genes[&gid]);
                    let _ = tx.send(BgEvent::MutTxLoaded {
                        gene: gid,
                        tx_list: list,
                    });
                    ctx.request_repaint();
                }
            }
        });
    }

    fn spawn_mutate(
        &mut self,
        ctx: &egui::Context,
        gid_raw: String,
        muts_raw: String,
        tx_sel: String,
    ) {
        let gid_raw = gid_raw.trim().to_string();
        let muts_raw = muts_raw.trim().to_string();
        if gid_raw.is_empty() {
            self.mut_tab.status = "请先输入基因号".to_string();
            return;
        }
        if muts_raw.is_empty() {
            self.mut_tab.status = "请先输入 CDS 点突变位点（例如 125C>G）".to_string();
            return;
        }

        self.mut_tab.busy = true;
        self.mut_tab.status = "正在计算点突变引物与 7F/8R 片段估算…".to_string();

        let last_ko = self.last_ko.clone();
        let tx_opt = if tx_sel.trim().is_empty() {
            None
        } else {
            Some(tx_sel.trim().to_string())
        };
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        let reg = self.registry.clone();
        let cfg = self.cfg.clone();
        let thermo = self.thermo.clone();

        std::thread::spawn(move || {
            let t0 = Instant::now();
            let loaded = {
                let mut guard = reg.write().unwrap();
                guard.active_dataset()
            };
            let (profile, ds) = match loaded {
                Ok(pair) => pair,
                Err(e) => {
                    let _ = tx.send(BgEvent::MutErr(e.to_string()));
                    ctx.request_repaint();
                    return;
                }
            };
            let resolved = ds.resolve(&gid_raw);
            let outer = last_ko.as_ref().and_then(|list| {
                list.iter().find_map(|o| {
                    if let DesignOutcome::Ok(r) = o {
                        if Some(&r.gene) == resolved.as_ref() {
                            return Some(r.primers.clone());
                        }
                    }
                    None
                })
            });

            match design_mutations(
                &ds,
                &cfg,
                &thermo,
                &gid_raw,
                &muts_raw,
                tx_opt.as_deref(),
                outer.as_ref(),
            ) {
                Ok(res) => {
                    let svg_rgba = if !res.svg.is_empty() {
                        fonts::render_svg_to_rgba(&res.svg, SVG_PREVIEW_SCALE).ok()
                    } else {
                        None
                    };
                    let m = meta(&cfg, &thermo, Some(&profile));
                    let _ = tx.send(BgEvent::MutDone {
                        result: res,
                        svg_rgba,
                        meta: m,
                        elapsed_s: t0.elapsed().as_secs_f64(),
                    });
                }
                Err(e) => {
                    let _ = tx.send(BgEvent::MutErr(e.to_string()));
                }
            }
            ctx.request_repaint();
        });
    }

    fn spawn_select_genome(&mut self, ctx: &egui::Context, id: String) {
        self.genome_modal.busy = true;
        self.genome_modal.set_msg("正在加载并切换基因组…", false);
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        let reg = self.registry.clone();
        let cfg = self.cfg.clone();
        let thermo = self.thermo.clone();

        std::thread::spawn(move || {
            let res = {
                let mut guard = reg.write().unwrap();
                match guard.select(&id) {
                    Ok((prof, _ds)) => {
                        let (aid, list) = guard.list_profiles();
                        Ok((prof, aid, list))
                    }
                    Err(e) => Err(e),
                }
            };
            match res {
                Ok((profile, active_id, profiles)) => {
                    let m = meta(&cfg, &thermo, Some(&profile));
                    let _ = tx.send(BgEvent::GenomeSwitched {
                        profile,
                        active_id,
                        profiles,
                        meta: m,
                    });
                }
                Err(e) => {
                    let _ = tx.send(BgEvent::GenomeErr(format!("切换失败：{}", e)));
                }
            }
            ctx.request_repaint();
        });
    }

    fn spawn_add_genome(
        &mut self,
        ctx: &egui::Context,
        name: String,
        description: String,
        genome_path: String,
        annotation_path: String,
        copy_to_data: bool,
        activate: bool,
    ) {
        if name.is_empty() || genome_path.is_empty() || annotation_path.is_empty() {
            self.genome_modal
                .set_msg("请填写基因组名称、FASTA 路径和注释文件路径", true);
            return;
        }
        self.genome_modal.busy = true;
        self.genome_modal
            .set_msg("正在校验本地文件并建立区间索引…", false);
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        let reg = self.registry.clone();
        let cfg = self.cfg.clone();
        let thermo = self.thermo.clone();

        std::thread::spawn(move || {
            let fa = PathBuf::from(genome_path);
            let ann = PathBuf::from(annotation_path);
            let res = {
                let mut guard = reg.write().unwrap();
                match guard.add_local(&name, &description, &fa, &ann, copy_to_data, activate) {
                    Ok((prof, _ds)) => {
                        let (aid, list) = guard.list_profiles();
                        let ap = list.iter().find(|p| p.id == aid).cloned();
                        Ok((prof, aid, list, ap))
                    }
                    Err(e) => Err(e),
                }
            };
            match res {
                Ok((profile, active_id, profiles, active_prof)) => {
                    let m = meta(&cfg, &thermo, active_prof.as_ref());
                    let _ = tx.send(BgEvent::GenomeAdded {
                        profile,
                        active_id,
                        profiles,
                        meta: m,
                        activated: activate,
                    });
                }
                Err(e) => {
                    let _ = tx.send(BgEvent::GenomeErr(format!("添加失败：{}", e)));
                }
            }
            ctx.request_repaint();
        });
    }

    fn spawn_delete_genome(&mut self, ctx: &egui::Context, id: String, name: String) {
        self.genome_modal.busy = true;
        self.genome_modal.set_msg("正在删除基因组…", false);
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        let reg = self.registry.clone();
        let cfg = self.cfg.clone();
        let thermo = self.thermo.clone();

        std::thread::spawn(move || {
            let res = {
                let mut guard = reg.write().unwrap();
                match guard.delete(&id) {
                    Ok(aid) => {
                        let (_, list) = guard.list_profiles();
                        let ap = list.iter().find(|p| p.id == aid).cloned();
                        Ok((aid, list, ap))
                    }
                    Err(e) => Err(e),
                }
            };
            match res {
                Ok((active_id, profiles, active_prof)) => {
                    let m = meta(&cfg, &thermo, active_prof.as_ref());
                    let _ = tx.send(BgEvent::GenomeDeleted {
                        name,
                        active_id,
                        profiles,
                        meta: m,
                    });
                }
                Err(e) => {
                    let _ = tx.send(BgEvent::GenomeErr(format!("删除失败：{}", e)));
                }
            }
            ctx.request_repaint();
        });
    }

    fn save_bytes_dialog(
        &self,
        ctx: &egui::Context,
        default_name: String,
        filter_name: &'static str,
        ext: &'static str,
        bytes: Vec<u8>,
    ) {
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            if let Some(path) = rfd::FileDialog::new()
                .set_file_name(&default_name)
                .add_filter(filter_name, &[ext])
                .save_file()
            {
                match std::fs::write(&path, &bytes) {
                    Ok(()) => {
                        let _ = tx.send(BgEvent::Toast {
                            msg: format!("已保存：{}", path.display()),
                            is_err: false,
                        });
                    }
                    Err(e) => {
                        let _ = tx.send(BgEvent::Toast {
                            msg: format!("保存失败：{}", e),
                            is_err: true,
                        });
                    }
                }
                ctx.request_repaint();
            }
        });
    }

    fn save_svg_as_png_dialog(&self, ctx: &egui::Context, default_name: String, svg: String) {
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let Some(path) = rfd::FileDialog::new()
                .set_file_name(&default_name)
                .add_filter("PNG 图片", &["png"])
                .save_file()
            else {
                return;
            };
            match fonts::render_svg_to_png(&svg, SVG_EXPORT_PNG_SCALE)
                .and_then(|bytes| std::fs::write(&path, bytes).map_err(Into::into))
            {
                Ok(()) => {
                    let _ = tx.send(BgEvent::Toast {
                        msg: format!("已保存高清 PNG：{}", path.display()),
                        is_err: false,
                    });
                }
                Err(e) => {
                    let _ = tx.send(BgEvent::Toast {
                        msg: format!("PNG 导出失败：{}", e),
                        is_err: true,
                    });
                }
            }
            ctx.request_repaint();
        });
    }

    fn handle_ko_actions(&mut self, ctx: &egui::Context, actions: Vec<KoAction>) {
        for action in actions {
            match action {
                KoAction::RunDesign {
                    gids,
                    prompt_lnc,
                    ignore_tx,
                } => self.spawn_ko_design(ctx, gids, prompt_lnc, ignore_tx),
                KoAction::ExportXlsx => {
                    if let Some(res) = &self.last_ko {
                        match export_ko_xlsx(res, &self.meta) {
                            Ok(bytes) => self.save_bytes_dialog(
                                ctx,
                                "primers.xlsx".to_string(),
                                "Excel 工作簿",
                                "xlsx",
                                bytes,
                            ),
                            Err(e) => self.show_toast(format!("导出失败：{}", e), true),
                        }
                    }
                }
                KoAction::ExportCsv => {
                    if let Some(res) = &self.last_ko {
                        match export_ko_csv(res) {
                            Ok(bytes) => self.save_bytes_dialog(
                                ctx,
                                "primers.csv".to_string(),
                                "CSV 表格",
                                "csv",
                                bytes,
                            ),
                            Err(e) => self.show_toast(format!("导出失败：{}", e), true),
                        }
                    }
                }
                KoAction::CopyAllSeqs => {
                    let mut lines = Vec::new();
                    for c in &self.ko_tab.cards {
                        for s in &c.seqs {
                            lines.push(s.as_str());
                        }
                    }
                    if lines.is_empty() {
                        self.show_toast("没有可复制的序列", true);
                    } else {
                        let count = lines.len();
                        ctx.copy_text(lines.join("\n"));
                        self.show_toast(
                            format!("已复制 {} 条序列（不含接头，可直接粘进 Primer-BLAST）", count),
                            false,
                        );
                    }
                }
                KoAction::CopyText(text, msg) => {
                    ctx.copy_text(text);
                    self.show_toast(msg, false);
                }
                KoAction::Clear => {
                    self.ko_tab.gids_input.clear();
                    self.ko_tab.clear_results();
                    self.ko_tab.status.clear();
                    self.last_ko = None;
                }
                KoAction::SaveSvg { filename, svg } => {
                    self.save_bytes_dialog(ctx, filename, "SVG 矢量图", "svg", svg.into_bytes());
                }
                KoAction::SavePng { filename, svg } => {
                    self.save_svg_as_png_dialog(ctx, filename, svg);
                }
                KoAction::OpenLncModal { info } => {
                    let gids = if self.ko_tab.gids_input.trim().is_empty() {
                        info.gene.clone()
                    } else {
                        self.ko_tab.gids_input.trim().to_string()
                    };
                    let prefill = self.ko_tab.last_ignore.clone();
                    self.ko_tab
                        .lnc_modal
                        .show_hits(vec![info], WHEATSCAB_URL.to_string(), gids, &prefill);
                }
                KoAction::ZoomSvg { title, texture } => {
                    self.zoom_modal = Some(ZoomModalState { title, texture });
                }
            }
        }
    }

    fn handle_mut_actions(&mut self, ctx: &egui::Context, actions: Vec<MutAction>) {
        for action in actions {
            match action {
                MutAction::LoadTx(gid) => self.spawn_load_mut_tx(ctx, gid),
                MutAction::RunMutate { gid, muts, tx } => self.spawn_mutate(ctx, gid, muts, tx),
                MutAction::ExportXlsx => {
                    if let Some(res) = &self.last_mut {
                        match export_mut_xlsx(res) {
                            Ok(bytes) => self.save_bytes_dialog(
                                ctx,
                                "mut_primers.xlsx".to_string(),
                                "Excel 工作簿",
                                "xlsx",
                                bytes,
                            ),
                            Err(e) => self.show_toast(format!("导出失败：{}", e), true),
                        }
                    }
                }
                MutAction::ExportCsv => {
                    if let Some(res) = &self.last_mut {
                        match export_mut_csv(res) {
                            Ok(bytes) => self.save_bytes_dialog(
                                ctx,
                                "mut_primers.csv".to_string(),
                                "CSV 表格",
                                "csv",
                                bytes,
                            ),
                            Err(e) => self.show_toast(format!("导出失败：{}", e), true),
                        }
                    }
                }
                MutAction::CopySeqs => {
                    if let Some(res) = &self.last_mut {
                        let mut lines = Vec::new();
                        for it in &res.items {
                            lines.push(it.pair.seq_f.as_str());
                            lines.push(it.pair.seq_r.as_str());
                        }
                        let count = lines.len();
                        ctx.copy_text(lines.join("\n"));
                        self.show_toast(format!("已复制 {} 条 Mut-F / Mut-R 序列（纯大写）", count), false);
                    }
                }
                MutAction::CopyText(text, msg) => {
                    ctx.copy_text(text);
                    self.show_toast(msg, false);
                }
                MutAction::Clear => {
                    self.mut_tab.gene_input.clear();
                    self.mut_tab.muts_input.clear();
                    self.mut_tab.clear_results();
                    self.mut_tab.status.clear();
                    self.last_mut = None;
                }
                MutAction::SaveSvg { filename, svg } => {
                    self.save_bytes_dialog(ctx, filename, "SVG 矢量图", "svg", svg.into_bytes());
                }
                MutAction::SavePng { filename, svg } => {
                    self.save_svg_as_png_dialog(ctx, filename, svg);
                }
                MutAction::ZoomSvg { title, texture } => {
                    self.zoom_modal = Some(ZoomModalState { title, texture });
                }
            }
        }
    }
}

impl eframe::App for PrimerApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.process_events();

        // Top navy header banner
        egui::TopBottomPanel::top("header_bar")
            .frame(
                egui::Frame::new()
                    .fill(theme::NAVY)
                    .inner_margin(egui::Margin::symmetric(24, 14)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.label(
                            egui::RichText::new("基因敲除与点突变引物设计工具（1F–8R · 回补点突变）")
                                .size(18.5)
                                .strong()
                                .color(egui::Color32::WHITE),
                        );
                        ui.add_space(2.0);
                        ui.label(
                            egui::RichText::new(
                                "Rust 原生 egui 桌面端 + 内置 libprimer3 · 支持自定义基因组与注释文件（FASTA / GFF3 / GTF）· 位置模式图 · 重叠延伸回补点突变",
                            )
                            .size(12.0)
                            .color(egui::Color32::from_rgba_unmultiplied(255, 255, 255, 200)),
                        );
                    });

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let quit_btn = egui::Button::new(
                            egui::RichText::new("退出")
                                .size(12.5)
                                .strong()
                                .color(egui::Color32::WHITE),
                        )
                        .fill(egui::Color32::from_rgba_unmultiplied(180, 35, 42, 190))
                        .stroke(egui::Stroke::NONE)
                        .corner_radius(egui::CornerRadius::same(7))
                        .min_size(egui::vec2(54.0, 28.0));
                        if ui.add(quit_btn).clicked() {
                            self.confirm_quit = true;
                        }

                        let mode_lbl = if self.dark_mode { "浅色" } else { "深色" };
                        let theme_btn = egui::Button::new(
                            egui::RichText::new(mode_lbl)
                                .size(12.0)
                                .strong()
                                .color(egui::Color32::WHITE),
                        )
                        .fill(egui::Color32::from_rgba_unmultiplied(255, 255, 255, 40))
                        .stroke(egui::Stroke::NONE)
                        .corner_radius(egui::CornerRadius::same(7))
                        .min_size(egui::vec2(52.0, 28.0));
                        if ui.add(theme_btn).clicked() {
                            self.dark_mode = !self.dark_mode;
                            theme::apply_theme(ctx, self.dark_mode);
                        }

                        egui::Frame::new()
                            .fill(egui::Color32::from_rgba_unmultiplied(255, 255, 255, 42))
                            .corner_radius(egui::CornerRadius::same(12))
                            .inner_margin(egui::Margin::symmetric(9, 3))
                            .show(ui, |ui| {
                                ui.label(
                                    egui::RichText::new(format!("v{}", self.meta.version))
                                        .size(11.5)
                                        .strong()
                                        .color(egui::Color32::WHITE),
                                );
                            });
                    });
                });
            });

        // Bottom metadata footer
        egui::TopBottomPanel::bottom("footer_bar")
            .frame(
                egui::Frame::new()
                    .fill(if self.dark_mode {
                        theme::CANVAS_DARK
                    } else {
                        theme::CANVAS_LIGHT
                    })
                    .stroke(egui::Stroke::new(1.0_f32, theme::border_color(self.dark_mode)))
                    .inner_margin(egui::Margin::symmetric(24, 8)),
            )
            .show(ctx, |ui| {
                let muted = theme::muted_color(self.dark_mode);
                ui.vertical_centered(|ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(
                            egui::RichText::new(format!(
                                "工具 v{}  ·  后端 {} {}  ·  日期 {}  ·  基因组 {}",
                                self.meta.version,
                                self.meta.backend,
                                self.meta.backend_ver,
                                self.meta.date,
                                self.meta.genome
                            ))
                            .size(11.5)
                            .color(muted),
                        );
                    });
                    ui.horizontal_wrapped(|ui| {
                        ui.label(
                            egui::RichText::new(
                                "引物为自动设计结果，下单前请用 Primer-BLAST 复核；转化子判读以 5F–6R 无带为准。参考数据库：",
                            )
                            .size(11.5)
                            .color(muted),
                        );
                        if ui
                            .link(egui::RichText::new("wheatscab.com").size(11.5))
                            .clicked()
                        {
                            let _ = open::that(&self.meta.wheatscab_url);
                        }
                    });
                });
            });

        // Main scrollable workspace
        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(if self.dark_mode {
                        theme::CANVAS_DARK
                    } else {
                        theme::CANVAS_LIGHT
                    })
                    .inner_margin(egui::Margin::symmetric(24, 14)),
            )
            .show(ctx, |ui| {
                egui::ScrollArea::vertical()
                    .id_salt("main_scroll")
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        // Genome selector bar
                        let mut pending_switch: Option<String> = None;
                        theme::card_frame(self.dark_mode).show(ui, |ui| {
                            ui.horizontal_wrapped(|ui| {
                                ui.label(
                                    egui::RichText::new("当前基因组")
                                        .size(12.8)
                                        .strong()
                                        .color(if self.dark_mode {
                                            egui::Color32::WHITE
                                        } else {
                                            theme::NAVY
                                        }),
                                );
                                let cur_name = self
                                    .active_profile()
                                    .map(|p| {
                                        if p.is_builtin {
                                            format!("{}（内置）", p.name)
                                        } else {
                                            p.name.clone()
                                        }
                                    })
                                    .unwrap_or_else(|| "默认基因组".to_string());
                                let mut selected_id = self.active_id.clone();
                                egui::ComboBox::from_id_salt("genome_top_combo")
                                    .selected_text(cur_name)
                                    .width(340.0)
                                    .show_ui(ui, |ui| {
                                        for p in &self.profiles {
                                            let lbl = if p.is_builtin {
                                                format!("{}（内置）", p.name)
                                            } else {
                                                p.name.clone()
                                            };
                                            ui.selectable_value(&mut selected_id, p.id.clone(), lbl);
                                        }
                                    });
                                if selected_id != self.active_id && !self.genome_modal.busy {
                                    pending_switch = Some(selected_id);
                                }
                                if let Some(prof) = self.active_profile() {
                                    ui.label(
                                        egui::RichText::new(fmt_profile_stat(prof))
                                            .size(12.0)
                                            .color(theme::muted_color(self.dark_mode)),
                                    );
                                }
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        if theme::mini_btn(ui, "+ 添加 / 管理基因组", self.dark_mode)
                                            .clicked()
                                        {
                                            self.genome_modal.msg.clear();
                                            self.genome_modal.open = true;
                                        }
                                    },
                                );
                            });
                        });
                        if let Some(id) = pending_switch {
                            self.spawn_select_genome(ctx, id);
                        }

                        ui.add_space(10.0);

                        // Mode tabs
                        ui.horizontal(|ui| {
                            for (tab, label) in [
                                (ActiveTab::Ko, "敲除引物 (1F–8R)"),
                                (ActiveTab::Mut, "回补点突变 (Mut-F / Mut-R)"),
                            ] {
                                let active = self.active_tab == tab;
                                let btn = egui::Button::new(
                                    egui::RichText::new(label)
                                        .size(13.8)
                                        .strong()
                                        .color(if active {
                                            egui::Color32::WHITE
                                        } else if self.dark_mode {
                                            theme::TEXT_DARK
                                        } else {
                                            egui::Color32::from_rgb(0x3D, 0x4B, 0x5C)
                                        }),
                                )
                                .fill(if active {
                                    theme::NAVY
                                } else if self.dark_mode {
                                    egui::Color32::from_rgb(0x23, 0x2D, 0x3A)
                                } else {
                                    egui::Color32::from_rgb(0xEE, 0xF1, 0xF5)
                                })
                                .stroke(egui::Stroke::new(
                                    1.0_f32,
                                    if active {
                                        theme::NAVY
                                    } else {
                                        theme::border_color(self.dark_mode)
                                    },
                                ))
                                .corner_radius(egui::CornerRadius::same(9))
                                .min_size(egui::vec2(170.0, 36.0));
                                if ui.add(btn).clicked() {
                                    self.active_tab = tab;
                                }
                            }
                        });

                        ui.add_space(10.0);

                        // Active tab content
                        let samples = self.sample_genes();
                        match self.active_tab {
                            ActiveTab::Ko => {
                                let actions = self.ko_tab.render(
                                    ctx,
                                    ui,
                                    &self.markers,
                                    &samples,
                                    &self.meta.warn,
                                    self.dark_mode,
                                );
                                self.handle_ko_actions(ctx, actions);
                            }
                            ActiveTab::Mut => {
                                let first_sample = samples.first().map(|s| s.as_str());
                                let actions = self.mut_tab.render(
                                    ctx,
                                    ui,
                                    first_sample,
                                    self.dark_mode,
                                );
                                self.handle_mut_actions(ctx, actions);
                            }
                        }

                        ui.add_space(20.0);
                    });
            });

        // Genome manager modal
        let g_actions = self
            .genome_modal
            .render(ctx, &self.active_id, &self.profiles, self.dark_mode);
        for action in g_actions {
            match action {
                GenomeAction::Select(id) => self.spawn_select_genome(ctx, id),
                GenomeAction::Delete(id, name) => self.spawn_delete_genome(ctx, id, name),
                GenomeAction::AddLocal {
                    name,
                    description,
                    genome_path,
                    annotation_path,
                    copy_to_data,
                    activate,
                } => self.spawn_add_genome(
                    ctx,
                    name,
                    description,
                    genome_path,
                    annotation_path,
                    copy_to_data,
                    activate,
                ),
            }
        }

        // Zoomed SVG preview modal
        if let Some(zoom) = &self.zoom_modal {
            let mut open = true;
            let title = zoom.title.clone();
            let tex_id = zoom.texture.id();
            let tex_size = zoom.texture.size_vec2();
            egui::Window::new(title)
                .open(&mut open)
                .collapsible(false)
                .resizable(true)
                .default_size([1060.0, 420.0])
                .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                .show(ctx, |ui| {
                    egui::ScrollArea::both()
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            let w = ui.available_width().max(tex_size.x.min(1400.0));
                            let h = if tex_size.x > 0.0 {
                                w * (tex_size.y / tex_size.x)
                            } else {
                                360.0
                            };
                            ui.add(
                                egui::Image::new((tex_id, egui::vec2(w, h)))
                                    .corner_radius(egui::CornerRadius::same(6)),
                            );
                        });
                });
            if !open {
                self.zoom_modal = None;
            }
        }

        // Quit confirmation dialog
        if self.confirm_quit {
            let mut open = true;
            let mut do_quit = false;
            egui::Window::new("确认退出")
                .open(&mut open)
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                .show(ctx, |ui| {
                    ui.label("确定退出「敲除引物设计工具 v3.0」？");
                    ui.add_space(10.0);
                    ui.horizontal(|ui| {
                        if theme::danger_btn(ui, "确定退出", self.dark_mode).clicked() {
                            do_quit = true;
                        }
                        if theme::ghost_btn(ui, "取消", true, self.dark_mode).clicked() {
                            self.confirm_quit = false;
                        }
                    });
                });
            if do_quit {
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            } else if !open {
                self.confirm_quit = false;
            }
        }

        // Floating toast notification
        if let Some(toast) = &self.toast {
            let now = Instant::now();
            if now >= toast.until {
                self.toast = None;
            } else {
                let bg = if toast.is_err {
                    theme::DANGER_FG
                } else {
                    theme::NAVY
                };
                egui::Area::new(egui::Id::new("toast_overlay"))
                    .anchor(egui::Align2::CENTER_BOTTOM, [0.0, -56.0])
                    .order(egui::Order::Foreground)
                    .interactable(false)
                    .show(ctx, |ui| {
                        egui::Frame::new()
                            .fill(bg)
                            .corner_radius(egui::CornerRadius::same(20))
                            .inner_margin(egui::Margin::symmetric(18, 9))
                            .shadow(egui::Shadow {
                                offset: [0, 4],
                                blur: 16,
                                spread: 0,
                                color: egui::Color32::from_black_alpha(70),
                            })
                            .show(ui, |ui| {
                                ui.label(
                                    egui::RichText::new(&toast.msg)
                                        .size(13.0)
                                        .color(egui::Color32::WHITE),
                                );
                            });
                    });
                ctx.request_repaint_after(Duration::from_millis(120));
            }
        }
    }
}

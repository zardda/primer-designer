use crate::config::Config;
use crate::engine::{design_many, meta, split_gids, DesignOutcome, MetaInfo, PRIMER_ORDER};
use crate::export::{export_ko_csv, export_ko_xlsx, export_mut_csv, export_mut_xlsx};
use crate::genome::LncInfo;
use crate::mut_primer::{design_mutations, list_cds_transcripts, MutResult};
use crate::registry::{GenomeProfile, GenomeRegistry};
use crate::report::{render_text, verdict};
use crate::schematic::build_outcome_svg;
use crate::thermo::ThermoCalc;
use anyhow::{Context, Result};
use axum::body::Body;
use axum::extract::{DefaultBodyLimit, Multipart, State};
use axum::http::{header, StatusCode};
use axum::response::{Html, IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use base64::Engine as _;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, RwLock};
use tokio::io::AsyncWriteExt;

const INDEX_HTML: &str = include_str!("../web/index.html");

#[derive(Clone)]
pub struct AppState {
    pub app_dir: PathBuf,
    pub cfg: Arc<Config>,
    pub thermo: Arc<ThermoCalc>,
    pub registry: Arc<RwLock<GenomeRegistry>>,
    pub last_ko: Arc<Mutex<Option<Vec<DesignOutcome>>>>,
    pub last_mut: Arc<Mutex<Option<MutResult>>>,
    pub quit_hook: Option<Arc<dyn Fn() + Send + Sync>>,
    pub main_thread_exec: Option<Arc<dyn Fn(Box<dyn FnOnce() + Send>) + Send + Sync>>,
}

/// Run a native file dialog safely across platforms.
/// On macOS, AppKit panels (`NSOpenPanel`/`NSSavePanel`) must execute on the main GUI thread.
async fn run_dialog<T, F>(state: &AppState, f: F) -> Result<T>
where
    T: Send + 'static,
    F: FnOnce() -> T + Send + 'static,
{
    #[cfg(target_os = "macos")]
    if let Some(exec) = state.main_thread_exec.clone() {
        let (tx, rx) = tokio::sync::oneshot::channel();
        exec(Box::new(move || {
            let _ = tx.send(f());
        }));
        return rx
            .await
            .map_err(|_| anyhow::anyhow!("主线程文件对话框已取消或异常退出"));
    }
    let _ = state;
    tokio::task::spawn_blocking(f)
        .await
        .map_err(|e| anyhow::anyhow!("文件对话框任务异常: {}", e))
}

#[derive(Debug, Serialize)]
struct DesignItemJson {
    gene: String,
    failed: bool,
    miss: bool,
    marker: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    tag: Option<String>,
    text: String,
    svg: String,
    poly: bool,
    has_lnc: bool,
    lnc_info: Option<LncInfo>,
    ignored_tx: Vec<String>,
    seqs: Vec<String>,
}

fn outcome_to_item(o: &DesignOutcome) -> DesignItemJson {
    match o {
        DesignOutcome::Failed(f) => {
            let has_lnc = f
                .lnc_info
                .as_ref()
                .map_or(false, |l| l.has_self || l.has_adj);
            DesignItemJson {
                gene: f.gene.clone(),
                failed: true,
                miss: f.miss,
                marker: f.marker.clone(),
                tag: None,
                text: render_text(o),
                svg: build_outcome_svg(o),
                poly: f.poly_info.as_ref().map_or(false, |p| p.has_poly),
                has_lnc,
                lnc_info: if has_lnc { f.lnc_info.clone() } else { None },
                ignored_tx: f.ignored_tx.clone(),
                seqs: Vec::new(),
            }
        }
        DesignOutcome::Ok(r) => {
            let has_lnc = r
                .lnc_info
                .as_ref()
                .map_or(false, |l| l.has_self || l.has_adj);
            let seqs = PRIMER_ORDER
                .iter()
                .map(|k| r.primers[*k].seq.clone())
                .collect();
            DesignItemJson {
                gene: r.gene.clone(),
                failed: false,
                miss: false,
                marker: r.marker.clone(),
                tag: Some(verdict(r).0.to_string()),
                text: render_text(o),
                svg: build_outcome_svg(o),
                poly: r.poly_info.has_poly,
                has_lnc,
                lnc_info: if has_lnc { r.lnc_info.clone() } else { None },
                ignored_tx: r.ignored_tx.clone(),
                seqs,
            }
        }
    }
}

fn json_err(msg: impl Into<String>) -> Json<Value> {
    Json(json!({ "ok": false, "msg": msg.into() }))
}

fn current_meta(state: &AppState, profile: Option<&GenomeProfile>) -> MetaInfo {
    meta(&state.cfg, &state.thermo, profile)
}

fn sanitize_filename(raw: &str, fallback: &str) -> String {
    let base = Path::new(raw)
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| fallback.to_string());
    let cleaned: String = base
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-') {
                c
            } else {
                '_'
            }
        })
        .collect();
    if cleaned.trim_matches('.').is_empty() {
        fallback.to_string()
    } else {
        cleaned
    }
}

async fn index_handler() -> Html<&'static str> {
    Html(INDEX_HTML)
}

async fn init_handler(State(state): State<AppState>) -> Json<Value> {
    let (active_id, profiles, active_profile) = {
        let reg = state.registry.read().unwrap();
        let (aid, list) = reg.list_profiles();
        let ap = list.iter().find(|p| p.id == aid).cloned();
        (aid, list, ap)
    };
    Json(json!({
        "ok": true,
        "active_id": active_id,
        "active_genome": active_profile,
        "genomes": profiles,
        "markers": state.cfg.marker_list_json(),
        "meta": current_meta(&state, active_profile.as_ref()),
    }))
}

async fn genomes_list_handler(State(state): State<AppState>) -> Json<Value> {
    let (active_id, profiles) = {
        let reg = state.registry.read().unwrap();
        reg.list_profiles()
    };
    Json(json!({
        "ok": true,
        "active_id": active_id,
        "genomes": profiles,
    }))
}

#[derive(Deserialize)]
struct LocalGenomeReq {
    name: String,
    #[serde(default)]
    description: String,
    genome_path: String,
    annotation_path: String,
    #[serde(default)]
    copy_to_data: bool,
    #[serde(default = "default_true")]
    activate: bool,
}

fn default_true() -> bool {
    true
}

async fn genomes_local_handler(
    State(state): State<AppState>,
    Json(req): Json<LocalGenomeReq>,
) -> Json<Value> {
    let fa = PathBuf::from(req.genome_path.trim().trim_matches('"'));
    let ann = PathBuf::from(req.annotation_path.trim().trim_matches('"'));
    let name = req.name.trim().to_string();
    let desc = req.description.trim().to_string();
    let copy = req.copy_to_data;
    let activate = req.activate;
    let st = state.clone();

    let res = tokio::task::spawn_blocking(move || {
        let mut reg = st.registry.write().unwrap();
        let (profile, _ds) = reg.add_local(&name, &desc, &fa, &ann, copy, activate)?;
        let (active_id, profiles) = reg.list_profiles();
        let active_profile = profiles.iter().find(|p| p.id == active_id).cloned();
        Ok::<_, anyhow::Error>((profile, active_id, profiles, active_profile))
    })
    .await;

    match res {
        Ok(Ok((profile, active_id, profiles, active_profile))) => {
            if activate {
                *state.last_ko.lock().unwrap() = None;
                *state.last_mut.lock().unwrap() = None;
            }
            Json(json!({
                "ok": true,
                "profile": profile,
                "active_id": active_id,
                "genomes": profiles,
                "meta": current_meta(&state, active_profile.as_ref()),
            }))
        }
        Ok(Err(e)) => json_err(e.to_string()),
        Err(e) => json_err(format!("内部任务异常: {}", e)),
    }
}

async fn genomes_upload_handler(
    State(state): State<AppState>,
    mut multipart: Multipart,
) -> Json<Value> {
    let mut name = String::new();
    let mut description = String::new();
    let mut activate = true;
    let mut genome_file: Option<PathBuf> = None;
    let mut ann_file: Option<PathBuf> = None;

    // Create a unique staging directory under data/custom/
    let staging_id = format!("tmp-{}", chrono::Local::now().format("%Y%m%d%H%M%S%3f"));
    let custom_dir = {
        let reg = state.registry.read().unwrap();
        reg.custom_dir().to_path_buf()
    };
    let stage_dir = custom_dir.join(&staging_id);
    if let Err(e) = tokio::fs::create_dir_all(&stage_dir).await {
        return json_err(format!("无法创建自定义基因组目录: {}", e));
    }

    let cleanup = |dir: PathBuf| {
        tokio::spawn(async move {
            let _ = tokio::fs::remove_dir_all(dir).await;
        });
    };

    while let Ok(Some(mut field)) = multipart.next_field().await {
        let field_name = field.name().unwrap_or("").to_string();
        match field_name.as_str() {
            "name" => {
                if let Ok(t) = field.text().await {
                    name = t.trim().to_string();
                }
            }
            "description" => {
                if let Ok(t) = field.text().await {
                    description = t.trim().to_string();
                }
            }
            "activate" => {
                if let Ok(t) = field.text().await {
                    let s = t.trim().to_ascii_lowercase();
                    activate = matches!(s.as_str(), "1" | "true" | "yes" | "on");
                }
            }
            "genome" | "annotation" => {
                let fallback = if field_name == "genome" {
                    "genome.fa"
                } else {
                    "annotation.gff3"
                };
                let orig = field.file_name().unwrap_or(fallback);
                let safe = sanitize_filename(orig, fallback);
                let dst = stage_dir.join(&safe);
                let mut file = match tokio::fs::File::create(&dst).await {
                    Ok(f) => f,
                    Err(e) => {
                        cleanup(stage_dir);
                        return json_err(format!("写入上传文件失败: {}", e));
                    }
                };
                let mut bytes_written = 0u64;
                loop {
                    match field.chunk().await {
                        Ok(Some(chunk)) => {
                            bytes_written += chunk.len() as u64;
                            if let Err(e) = file.write_all(&chunk).await {
                                drop(file);
                                cleanup(stage_dir);
                                return json_err(format!("写入上传文件失败: {}", e));
                            }
                        }
                        Ok(None) => break,
                        Err(e) => {
                            drop(file);
                            cleanup(stage_dir);
                            return json_err(format!("接收上传数据失败: {}", e));
                        }
                    }
                }
                if let Err(e) = file.flush().await {
                    cleanup(stage_dir);
                    return json_err(format!("刷新上传文件失败: {}", e));
                }
                if bytes_written == 0 {
                    cleanup(stage_dir);
                    return json_err(format!("上传的 {} 文件为空", field_name));
                }
                if field_name == "genome" {
                    genome_file = Some(dst);
                } else {
                    ann_file = Some(dst);
                }
            }
            _ => {}
        }
    }

    let (Some(staged_fa), Some(staged_ann)) = (genome_file, ann_file) else {
        cleanup(stage_dir);
        return json_err("请同时选择基因组 FASTA 文件和注释文件（GFF3 / GTF）");
    };
    if name.is_empty() {
        cleanup(stage_dir);
        return json_err("请填写基因组名称");
    }

    // Rename staging directory to clean final ID before registering
    let final_id = {
        let reg = state.registry.read().unwrap();
        reg.generate_id(&name)
    };
    let final_dir = custom_dir.join(&final_id);
    let (final_fa, final_ann) = if tokio::fs::rename(&stage_dir, &final_dir).await.is_ok() {
        (
            final_dir.join(staged_fa.file_name().unwrap()),
            final_dir.join(staged_ann.file_name().unwrap()),
        )
    } else {
        (staged_fa, staged_ann)
    };

    let st = state.clone();
    let res = tokio::task::spawn_blocking(move || {
        let mut reg = st.registry.write().unwrap();
        let (profile, _ds) =
            reg.add_managed(final_id, &name, &description, &final_fa, &final_ann, activate)?;
        let (active_id, profiles) = reg.list_profiles();
        let active_profile = profiles.iter().find(|p| p.id == active_id).cloned();
        Ok::<_, anyhow::Error>((profile, active_id, profiles, active_profile))
    })
    .await;

    match res {
        Ok(Ok((profile, active_id, profiles, active_profile))) => {
            if activate {
                *state.last_ko.lock().unwrap() = None;
                *state.last_mut.lock().unwrap() = None;
            }
            Json(json!({
                "ok": true,
                "profile": profile,
                "active_id": active_id,
                "genomes": profiles,
                "meta": current_meta(&state, active_profile.as_ref()),
            }))
        }
        Ok(Err(e)) => json_err(e.to_string()),
        Err(e) => json_err(format!("内部任务异常: {}", e)),
    }
}

#[derive(Deserialize)]
struct IdReq {
    id: String,
}

async fn genomes_select_handler(
    State(state): State<AppState>,
    Json(req): Json<IdReq>,
) -> Json<Value> {
    let id = req.id.trim().to_string();
    let st = state.clone();
    let res = tokio::task::spawn_blocking(move || {
        let mut reg = st.registry.write().unwrap();
        let (profile, _ds) = reg.select(&id)?;
        let (active_id, profiles) = reg.list_profiles();
        Ok::<_, anyhow::Error>((profile, active_id, profiles))
    })
    .await;

    match res {
        Ok(Ok((profile, active_id, profiles))) => {
            *state.last_ko.lock().unwrap() = None;
            *state.last_mut.lock().unwrap() = None;
            Json(json!({
                "ok": true,
                "active_id": active_id,
                "profile": profile,
                "genomes": profiles,
                "meta": current_meta(&state, Some(&profile)),
            }))
        }
        Ok(Err(e)) => json_err(e.to_string()),
        Err(e) => json_err(format!("内部任务异常: {}", e)),
    }
}

async fn genomes_delete_handler(
    State(state): State<AppState>,
    Json(req): Json<IdReq>,
) -> Json<Value> {
    let id = req.id.trim().to_string();
    let st = state.clone();
    let res = tokio::task::spawn_blocking(move || {
        let mut reg = st.registry.write().unwrap();
        let active_id = reg.delete(&id)?;
        let (_, profiles) = reg.list_profiles();
        let active_profile = profiles.iter().find(|p| p.id == active_id).cloned();
        Ok::<_, anyhow::Error>((active_id, profiles, active_profile))
    })
    .await;

    match res {
        Ok(Ok((active_id, profiles, active_profile))) => {
            *state.last_ko.lock().unwrap() = None;
            *state.last_mut.lock().unwrap() = None;
            Json(json!({
                "ok": true,
                "active_id": active_id,
                "genomes": profiles,
                "meta": current_meta(&state, active_profile.as_ref()),
            }))
        }
        Ok(Err(e)) => json_err(e.to_string()),
        Err(e) => json_err(format!("内部任务异常: {}", e)),
    }
}

#[derive(Deserialize)]
struct DesignReq {
    #[serde(default)]
    gids: String,
    #[serde(default)]
    marker: String,
    #[serde(default)]
    prompt_lnc: bool,
    #[serde(default)]
    ignore_tx: String,
}

async fn design_handler(
    State(state): State<AppState>,
    Json(req): Json<DesignReq>,
) -> Json<Value> {
    let gids = split_gids(&req.gids);
    if gids.is_empty() {
        return json_err("请先输入基因号");
    }
    let marker = req.marker.trim().to_string();
    if !state.cfg.markers.contains_key(&marker) {
        let opts: Vec<&str> = state.cfg.markers.keys().map(|s| s.as_str()).collect();
        return json_err(format!("请先选择筛选标记盒（{}）", opts.join(" / ")));
    }
    let ignore_tx = req.ignore_tx;
    let prompt_lnc = req.prompt_lnc;
    let st = state.clone();

    let res = tokio::task::spawn_blocking(move || {
        let (profile, ds) = {
            let mut reg = st.registry.write().unwrap();
            reg.active_dataset()?
        };
        if prompt_lnc {
            let hits = ds.inspect_lnc(&gids, &ignore_tx);
            if !hits.is_empty() {
                return Ok::<_, anyhow::Error>(json!({
                    "ok": true,
                    "need_lnc_confirm": true,
                    "lnc_hits": hits,
                    "url": crate::config::WHEATSCAB_URL,
                }));
            }
        }
        let outcomes = design_many(&ds, &st.cfg, &st.thermo, &gids, Some(&marker), &ignore_tx)?;
        let items: Vec<DesignItemJson> = outcomes.iter().map(outcome_to_item).collect();
        let ok_n = items.iter().filter(|it| !it.failed).count();
        let n = items.len();
        let m = meta(&st.cfg, &st.thermo, Some(&profile));
        *st.last_ko.lock().unwrap() = if ok_n > 0 { Some(outcomes) } else { None };
        Ok(json!({
            "ok": true,
            "items": items,
            "meta": m,
            "marker": marker,
            "n": n,
            "ok_n": ok_n,
        }))
    })
    .await;

    match res {
        Ok(Ok(val)) => Json(val),
        Ok(Err(e)) => json_err(e.to_string()),
        Err(e) => json_err(format!("内部任务异常: {}", e)),
    }
}

#[derive(Deserialize)]
struct MutateReq {
    #[serde(default)]
    gid: String,
    #[serde(default)]
    muts: String,
    #[serde(default)]
    tx: String,
}

async fn mutate_handler(
    State(state): State<AppState>,
    Json(req): Json<MutateReq>,
) -> Json<Value> {
    let gid_raw = req.gid.trim().to_string();
    if gid_raw.is_empty() {
        return json_err("请先输入基因号");
    }
    let muts_raw = req.muts.trim().to_string();
    let tx = if req.tx.trim().is_empty() {
        None
    } else {
        Some(req.tx.trim().to_string())
    };
    let st = state.clone();

    let res = tokio::task::spawn_blocking(move || {
        let (profile, ds) = {
            let mut reg = st.registry.write().unwrap();
            reg.active_dataset()?
        };
        let resolved = ds.resolve(&gid_raw);
        let outer = {
            let guard = st.last_ko.lock().unwrap();
            guard.as_ref().and_then(|list| {
                list.iter().find_map(|o| {
                    if let DesignOutcome::Ok(r) = o {
                        if Some(&r.gene) == resolved.as_ref() {
                            return Some(r.primers.clone());
                        }
                    }
                    None
                })
            })
        };
        let mut_res = design_mutations(
            &ds,
            &st.cfg,
            &st.thermo,
            &gid_raw,
            &muts_raw,
            tx.as_deref(),
            outer.as_ref(),
        )?;
        let m = meta(&st.cfg, &st.thermo, Some(&profile));
        *st.last_mut.lock().unwrap() = Some(mut_res.clone());
        Ok::<_, anyhow::Error>(json!({
            "ok": true,
            "result": mut_res,
            "meta": m,
        }))
    })
    .await;

    match res {
        Ok(Ok(val)) => Json(val),
        Ok(Err(e)) => json_err(e.to_string()),
        Err(e) => json_err(format!("内部任务异常: {}", e)),
    }
}

#[derive(Deserialize)]
struct MutTxReq {
    #[serde(default)]
    gid: String,
}

async fn mut_tx_handler(
    State(state): State<AppState>,
    Json(req): Json<MutTxReq>,
) -> Json<Value> {
    let gid_raw = req.gid.trim().to_string();
    let st = state.clone();
    let res = tokio::task::spawn_blocking(move || {
        let (_, ds) = {
            let mut reg = st.registry.write().unwrap();
            reg.active_dataset()?
        };
        let Some(gid) = ds.resolve(&gid_raw) else {
            return Ok::<_, anyhow::Error>(json!({ "ok": false, "msg": "未找到基因" }));
        };
        let txs = list_cds_transcripts(&ds.genes[&gid]);
        Ok(json!({ "ok": true, "gene": gid, "tx_list": txs }))
    })
    .await;

    match res {
        Ok(Ok(val)) => Json(val),
        Ok(Err(e)) => json_err(e.to_string()),
        Err(e) => json_err(format!("内部任务异常: {}", e)),
    }
}

fn file_response(data: Vec<u8>, ctype: &'static str, filename: &'static str) -> Response {
    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, ctype)
        .header(
            header::CONTENT_DISPOSITION,
            format!("attachment; filename=\"{}\"", filename),
        )
        .body(Body::from(data))
        .unwrap()
}

fn plain_err(code: StatusCode, msg: &str) -> Response {
    Response::builder()
        .status(code)
        .header(header::CONTENT_TYPE, "text/plain; charset=utf-8")
        .body(Body::from(msg.to_string()))
        .unwrap()
}

async fn excel_handler(State(state): State<AppState>) -> Response {
    let Some(res) = state.last_ko.lock().unwrap().clone() else {
        return plain_err(StatusCode::BAD_REQUEST, "还没有结果，请先生成引物。");
    };
    let active_prof = {
        let reg = state.registry.read().unwrap();
        reg.get_profile(reg.active_id()).cloned()
    };
    let m = current_meta(&state, active_prof.as_ref());
    match export_ko_xlsx(&res, &m) {
        Ok(bytes) => file_response(
            bytes,
            "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
            "primers.xlsx",
        ),
        Err(e) => plain_err(StatusCode::INTERNAL_SERVER_ERROR, &e.to_string()),
    }
}

async fn csv_handler(State(state): State<AppState>) -> Response {
    let Some(res) = state.last_ko.lock().unwrap().clone() else {
        return plain_err(StatusCode::BAD_REQUEST, "还没有结果，请先生成引物。");
    };
    match export_ko_csv(&res) {
        Ok(bytes) => file_response(bytes, "text/csv; charset=utf-8", "primers.csv"),
        Err(e) => plain_err(StatusCode::INTERNAL_SERVER_ERROR, &e.to_string()),
    }
}

async fn mut_excel_handler(State(state): State<AppState>) -> Response {
    let Some(res) = state.last_mut.lock().unwrap().clone() else {
        return plain_err(StatusCode::BAD_REQUEST, "还没有点突变结果，请先设计。");
    };
    match export_mut_xlsx(&res) {
        Ok(bytes) => file_response(
            bytes,
            "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
            "mut_primers.xlsx",
        ),
        Err(e) => plain_err(StatusCode::INTERNAL_SERVER_ERROR, &e.to_string()),
    }
}

async fn mut_csv_handler(State(state): State<AppState>) -> Response {
    let Some(res) = state.last_mut.lock().unwrap().clone() else {
        return plain_err(StatusCode::BAD_REQUEST, "还没有点突变结果，请先设计。");
    };
    match export_mut_csv(&res) {
        Ok(bytes) => file_response(bytes, "text/csv; charset=utf-8", "mut_primers.csv"),
        Err(e) => plain_err(StatusCode::INTERNAL_SERVER_ERROR, &e.to_string()),
    }
}

#[derive(Deserialize)]
struct NativePickFileReq {
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    filter_name: Option<String>,
    #[serde(default)]
    extensions: Option<Vec<String>>,
}

async fn native_pick_file_handler(
    State(state): State<AppState>,
    Json(req): Json<NativePickFileReq>,
) -> Json<Value> {
    let res = run_dialog(&state, move || {
        let mut dlg = rfd::FileDialog::new();
        if let Some(title) = req.title.filter(|s| !s.trim().is_empty()) {
            dlg = dlg.set_title(title);
        }
        if let Some(exts) = req.extensions {
            let ext_refs: Vec<&str> = exts.iter().map(|s| s.trim_start_matches('.')).collect();
            if !ext_refs.is_empty() {
                let fname = req.filter_name.as_deref().unwrap_or("支持的文件");
                dlg = dlg.add_filter(fname, &ext_refs);
            }
        }
        dlg.pick_file()
    })
    .await;

    match res {
        Ok(Some(path)) => Json(json!({
            "ok": true,
            "cancelled": false,
            "path": path.to_string_lossy().into_owned(),
        })),
        Ok(None) => Json(json!({
            "ok": true,
            "cancelled": true,
        })),
        Err(e) => json_err(format!("打开文件对话框失败: {}", e)),
    }
}

#[derive(Deserialize)]
struct NativeSaveExportReq {
    kind: String,
}

async fn native_save_export_handler(
    State(state): State<AppState>,
    Json(req): Json<NativeSaveExportReq>,
) -> Json<Value> {
    let (default_name, filter_name, ext, data) = match req.kind.as_str() {
        "ko_xlsx" => {
            let Some(res) = state.last_ko.lock().unwrap().clone() else {
                return json_err("还没有结果，请先生成引物。");
            };
            let active_prof = {
                let reg = state.registry.read().unwrap();
                reg.get_profile(reg.active_id()).cloned()
            };
            let m = current_meta(&state, active_prof.as_ref());
            match export_ko_xlsx(&res, &m) {
                Ok(b) => ("primers.xlsx", "Excel 工作簿", "xlsx", b),
                Err(e) => return json_err(e.to_string()),
            }
        }
        "ko_csv" => {
            let Some(res) = state.last_ko.lock().unwrap().clone() else {
                return json_err("还没有结果，请先生成引物。");
            };
            match export_ko_csv(&res) {
                Ok(b) => ("primers.csv", "CSV 表格", "csv", b),
                Err(e) => return json_err(e.to_string()),
            }
        }
        "mut_xlsx" => {
            let Some(res) = state.last_mut.lock().unwrap().clone() else {
                return json_err("还没有点突变结果，请先设计。");
            };
            match export_mut_xlsx(&res) {
                Ok(b) => ("mut_primers.xlsx", "Excel 工作簿", "xlsx", b),
                Err(e) => return json_err(e.to_string()),
            }
        }
        "mut_csv" => {
            let Some(res) = state.last_mut.lock().unwrap().clone() else {
                return json_err("还没有点突变结果，请先设计。");
            };
            match export_mut_csv(&res) {
                Ok(b) => ("mut_primers.csv", "CSV 表格", "csv", b),
                Err(e) => return json_err(e.to_string()),
            }
        }
        other => return json_err(format!("未知的导出类型：{}", other)),
    };

    let res = run_dialog(&state, move || -> Result<Option<String>> {
        let Some(path) = rfd::FileDialog::new()
            .set_file_name(default_name)
            .add_filter(filter_name, &[ext])
            .save_file()
        else {
            return Ok(None);
        };
        std::fs::write(&path, &data)?;
        Ok(Some(path.to_string_lossy().into_owned()))
    })
    .await;

    match res {
        Ok(Ok(Some(p))) => Json(json!({ "ok": true, "cancelled": false, "path": p })),
        Ok(Ok(None)) => Json(json!({ "ok": true, "cancelled": true })),
        Ok(Err(e)) => json_err(format!("保存文件失败: {}", e)),
        Err(e) => json_err(format!("内部任务异常: {}", e)),
    }
}

#[derive(Deserialize)]
struct NativeSaveFileReq {
    filename: String,
    #[serde(default)]
    filter_name: Option<String>,
    #[serde(default)]
    extensions: Option<Vec<String>>,
    content_base64: String,
}

async fn native_save_file_handler(
    State(state): State<AppState>,
    Json(req): Json<NativeSaveFileReq>,
) -> Json<Value> {
    let bytes = match base64::engine::general_purpose::STANDARD.decode(req.content_base64.trim()) {
        Ok(b) => b,
        Err(e) => return json_err(format!("文件数据解码失败: {}", e)),
    };
    let filename = sanitize_filename(&req.filename, "output");
    let res = run_dialog(&state, move || -> Result<Option<String>> {
        let mut dlg = rfd::FileDialog::new().set_file_name(&filename);
        if let Some(exts) = req.extensions {
            let ext_refs: Vec<&str> = exts.iter().map(|s| s.trim_start_matches('.')).collect();
            if !ext_refs.is_empty() {
                let fname = req.filter_name.as_deref().unwrap_or("文件");
                dlg = dlg.add_filter(fname, &ext_refs);
            }
        }
        let Some(path) = dlg.save_file() else {
            return Ok(None);
        };
        std::fs::write(&path, &bytes)?;
        Ok(Some(path.to_string_lossy().into_owned()))
    })
    .await;

    match res {
        Ok(Ok(Some(p))) => Json(json!({ "ok": true, "cancelled": false, "path": p })),
        Ok(Ok(None)) => Json(json!({ "ok": true, "cancelled": true })),
        Ok(Err(e)) => json_err(format!("保存文件失败: {}", e)),
        Err(e) => json_err(format!("内部任务异常: {}", e)),
    }
}

async fn quit_handler(State(state): State<AppState>) -> impl IntoResponse {
    if let Some(hook) = state.quit_hook.clone() {
        tokio::spawn(async move {
            tokio::time::sleep(std::time::Duration::from_millis(150)).await;
            hook();
        });
    } else {
        tokio::spawn(async {
            tokio::time::sleep(std::time::Duration::from_millis(400)).await;
            std::process::exit(0);
        });
    }
    Json(json!({ "ok": true }))
}

pub fn build_router(state: AppState) -> Router {
    Router::new()
        .route("/", get(index_handler))
        .route("/api/init", get(init_handler))
        .route("/api/genomes", get(genomes_list_handler))
        .route(
            "/api/genomes/upload",
            post(genomes_upload_handler).layer(DefaultBodyLimit::disable()),
        )
        .route("/api/genomes/local", post(genomes_local_handler))
        .route("/api/genomes/select", post(genomes_select_handler))
        .route("/api/genomes/delete", post(genomes_delete_handler))
        .route("/api/design", post(design_handler))
        .route("/api/mutate", post(mutate_handler))
        .route("/api/mut_tx", post(mut_tx_handler))
        .route("/api/excel", get(excel_handler))
        .route("/api/csv", get(csv_handler))
        .route("/api/mut_excel", get(mut_excel_handler))
        .route("/api/mut_csv", get(mut_csv_handler))
        .route("/api/native/pick_file", post(native_pick_file_handler))
        .route("/api/native/save_export", post(native_save_export_handler))
        .route(
            "/api/native/save_file",
            post(native_save_file_handler).layer(DefaultBodyLimit::max(64 * 1024 * 1024)),
        )
        .route("/api/quit", post(quit_handler))
        .with_state(state)
}

pub async fn bind_loopback_server(host: &str, port: u16) -> Result<(SocketAddr, tokio::net::TcpListener)> {
    let addr: SocketAddr = format!("{}:{}", host, port)
        .parse()
        .with_context(|| format!("无效的监听地址: {}:{}", host, port))?;
    let listener = tokio::net::TcpListener::bind(addr)
        .await
        .with_context(|| format!("无法绑定端口 {}", addr))?;
    let local_addr = listener.local_addr()?;
    Ok((local_addr, listener))
}

pub async fn run_server(state: AppState, host: &str, port: u16, no_browser: bool) -> Result<()> {
    let (local_addr, listener) = bind_loopback_server(host, port).await?;
    let url = format!("http://{}/", local_addr);

    let url_file = state.app_dir.join("网址.txt");
    let _ = std::fs::write(&url_file, format!("{}\n", url));

    println!("================================================================");
    println!("  敲除引物设计工具 (Rust 版)  已启动");
    println!();
    println!("  浏览器页面：{}", url);
    println!("  热力学后端：{} {}", state.thermo.backend().model_name(), state.thermo.backend().version());
    println!("  （网址也写在本文件夹的「网址.txt」里）");
    println!();
    println!("  用完请在页面点【退出】，或直接关掉这个窗口。");
    println!("================================================================");

    let skip_browser =
        no_browser || std::env::var("PRIMER_TOOL_NO_BROWSER").as_deref() == Ok("1");
    if !skip_browser {
        let open_url = url.clone();
        tokio::spawn(async move {
            tokio::time::sleep(std::time::Duration::from_millis(600)).await;
            let _ = open::that(&open_url);
        });
    }

    let app = build_router(state);
    axum::serve(listener, app).await?;
    Ok(())
}

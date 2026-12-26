# 基因敲除与点突变引物设计工具 v2.0 / Primer Designer v2.0

[中文说明](#中文说明) | [English](#english)

> **来源说明 / Origin Notice**
>
> - **中文**：本项目是对 [HaidonKing/fg-knockout-primer-designer](https://github.com/HaidonKing/fg-knockout-primer-designer) 的 **Rust v2.0 全面重构版本**，基于真菌 Split-Marker（分裂标记）基因敲除/替换策略（参考文献：[Goswami, 2012, PMID: 22183659](https://pubmed.ncbi.nlm.nih.gov/22183659/)）。
> - **English**: This repository is a **Rust v2.0 rewrite/refactoring** of [HaidonKing/fg-knockout-primer-designer](https://github.com/HaidonKing/fg-knockout-primer-designer), implementing the fungal split-marker targeted gene replacement primer design strategy (Reference: [Goswami, 2012, PMID: 22183659](https://pubmed.ncbi.nlm.nih.gov/22183659/)).

---

## 中文说明

### 1. 项目来源与重构亮点

本项目是对开源工具 [HaidonKing/fg-knockout-primer-designer](https://github.com/HaidonKing/fg-knockout-primer-designer) 的 **Rust v2.0 重构版**，在保持与原版引物设计规则及热力学口径一致的前提下，完成了以下升级：

- **纯 Rust + 静态内置 `libprimer3`**：通过 `cc` 在编译期静态链接 `vendor/libprimer3/`（`primer3 2.4.0` 的 `oligotm` / `thal`），无需 Python 运行环境，同时提供 `--backend pure` 纯 Rust 热力学计算回退模式。
- **独立桌面窗口应用**：基于 `tao` + `wry` + `rfd` 构建原生桌面窗口（Windows 使用系统 Edge WebView2，macOS 使用系统 WKWebView），无需打开外部浏览器或命令行黑框，并支持原生「另存为」与「浏览」文件对话框。
- **自定义基因组与注释管理**：内置禾谷镰孢菌（*Fusarium graminearum* PH-1，6 条染色体，17,189 个基因）；新增 Web UI、REST API、CLI 与 Rust 库接口，支持通过「上传文件」或「本地路径」添加自定义 FASTA（`.fa` / `.fasta` / `.fna` / `.gz`）与 GFF3 / GTF（明文或 `.gz`）文件。
- **跨平台打包支持**：
  - **Windows x64**：Inno Setup 安装包（`PrimerDesigner-2.0.0-Windows-x64-Setup.exe`）。
  - **macOS Apple Silicon（M 芯片 / `aarch64-apple-darwin`）**：提供 `.dmg` 与 `.pkg` 构建脚本（[`installer/macos/build_macos_dmg.sh`](installer/macos/build_macos_dmg.sh)）及 GitHub Actions 自动构建工作流（[`.github/workflows/build-installers.yml`](.github/workflows/build-installers.yml)）。

### 2. 核心功能

- **Split-Marker 基因敲除引物设计（`1F–8R`）**：
  - 基于双侧同源臂与筛选标记盒（内置 `HTK` 潮霉素 / `G418` 遗传霉素，可通过 `config.json` 自定义添加新筛选标记）自动设计 `1F–8R` 全套引物。
  - 集成全基因组 8-mer 精确种子特异性扫描、位置模式图（SVG / PNG 导出）、五节结构化文字报告，以及 Excel（`.xlsx`）和 CSV 导出。
  - 支持多基因批量输入（支持 `FG` / `FGSG` 或自定义注释的 ID / 别名，空格或逗号分隔）。
- **回补点突变引物设计（`Mut-F` / `Mut-R`）**：
  - 输入 CDS 单点突变位点（如 `125C>G` 或简写 `125G`），自动生成等长重叠延伸点突变引物及示意图，并支持 Excel / CSV 导出。

### 3. 安装与使用

#### 桌面客户端

前往 [GitHub Releases](https://github.com/zardda/primer-designer/releases) 下载对应平台安装包：

- **Windows x64**：下载并运行 `PrimerDesigner-2.0.0-Windows-x64-Setup.exe` 完成安装，双击桌面或开始菜单中的「敲除引物设计工具」启动。
- **macOS Apple Silicon（M 芯片）**：下载并安装 `PrimerDesigner-2.0.0-macOS-arm64.dmg` 或 `PrimerDesigner-2.0.0-macOS-arm64.pkg`。

#### 命令行模式（CLI）

若安装时勾选了添加到 `PATH`（或直接运行 `primer-designer`）：

```bash
# 默认启动独立桌面窗口应用
primer-designer

# 启动本地 Web 服务模式
primer-designer serve

# 查看 / 添加自定义基因组与注释
primer-designer genomes list
primer-designer genomes add --name "物种名" --genome a.fa.gz --annotation a.gff3.gz --copy --activate

# 批量设计敲除引物 (1F–8R)
primer-designer design --marker HTK FG2G33560

# 设计回补点突变引物 (Mut-F / Mut-R)
primer-designer mutate --gene FG2G33560 --muts 125C>G
```

#### 自定义配置

如需调整引物设计参数或新增第三种筛选标记盒（如 `NAT` / `bar`），请将 `config.json.example` 复制为 `config.json`，放置于以下任一目录后按需修改：

- 程序所在目录
- Windows：`%LOCALAPPDATA%\primer-designer\config.json`
- macOS：`~/Library/Application Support/primer-designer/config.json`

#### 从源码构建与测试

```bash
# 运行集成测试（含 libprimer3 FFI 与原版引物结果一致性校验）
cargo test --release

# 编译 Release 可执行文件
cargo build --release

# 在 macOS 上打包 Apple Silicon .app / .dmg / .pkg
bash installer/macos/build_macos_dmg.sh --pkg
```

### 4. 重要提醒

- 本工具的「特异性」评估采用全基因组 8-mer 精确种子扫描（3' 末 8 nt 零错配 + 全程 ≤2 错配），不等同于完整 BLAST；下单合成前建议将引物序列（不含接头）粘贴至 **NCBI Primer-BLAST** 复核。
- 转化子筛查以 `5F–6R` 无条带为主判据；`7F–8R` 扩增产物较长时，请使用长片段高保真 DNA 聚合酶并适当延长延伸时间。
- 若目标基因与邻近基因距离较近或涉及邻基因 UTR，建议补充检测邻基因 RT-qPCR 并完成目标基因回补实验。

---

## English

### 1. Origin & Refactoring Highlights

This project is a **Rust v2.0 rewrite/refactoring** of the open-source tool [HaidonKing/fg-knockout-primer-designer](https://github.com/HaidonKing/fg-knockout-primer-designer). While preserving exact parity with the original primer design rules and thermodynamic calculations, v2.0 introduces:

- **Pure Rust + Statically Linked `libprimer3`**: Compiles `vendor/libprimer3/` (`primer3 2.4.0` `oligotm` / `thal`) statically via `cc` at build time—eliminating any Python runtime dependency—and provides a pure-Rust fallback via `--backend pure`.
- **Standalone Native Desktop Window App**: Built with `tao`, `wry`, and `rfd` (system Edge WebView2 on Windows, system WKWebView on macOS), featuring native Save As / Browse dialogs with no external browser or console window.
- **Custom Genome & Annotation Management**: Bundles *Fusarium graminearum* PH-1 (6 chromosomes, 17,189 genes) by default, and adds Web UI, REST API, CLI, and Rust library interfaces to manage custom FASTA (`.fa` / `.fasta` / `.fna` / `.gz`) and GFF3 / GTF (plain or `.gz`) files via file upload or local path.
- **Cross-Platform Packaging**:
  - **Windows x64**: Inno Setup installer (`PrimerDesigner-2.0.0-Windows-x64-Setup.exe`).
  - **macOS Apple Silicon (`aarch64-apple-darwin`)**: `.dmg` & `.pkg` build script ([`installer/macos/build_macos_dmg.sh`](installer/macos/build_macos_dmg.sh)) and GitHub Actions workflow ([`.github/workflows/build-installers.yml`](.github/workflows/build-installers.yml)).

### 2. Key Features

- **Split-Marker Knockout Primer Design (`1F–8R`)**:
  - Automatically designs complete `1F–8R` primer sets flanking the target gene with selectable marker cassettes (built-in `HTK` and `G418`, extensible via `config.json`).
  - Includes genome-wide 8-mer exact seed specificity scanning, schematic diagrams (SVG / PNG export), structured 5-section text reports, and Excel (`.xlsx`) / CSV export.
  - Supports batch gene queries (`FG` / `FGSG` or custom annotation IDs / aliases, separated by spaces or commas).
- **Complementation / Overlap-Extension Point-Mutation Primers (`Mut-F` / `Mut-R`)**:
  - Takes CDS single-nucleotide substitutions (e.g., `125C>G` or shorthand `125G`) to generate equal-length overlap-extension mutation primers, schematic diagrams, and Excel / CSV exports.

### 3. Installation & Usage

#### Desktop Application

Download the installer for your platform from [GitHub Releases](https://github.com/zardda/primer-designer/releases):

- **Windows x64**: Download and run `PrimerDesigner-2.0.0-Windows-x64-Setup.exe`, then launch from the Desktop or Start Menu shortcut.
- **macOS Apple Silicon (M-series)**: Download and install `PrimerDesigner-2.0.0-macOS-arm64.dmg` or `PrimerDesigner-2.0.0-macOS-arm64.pkg`.

#### Command-Line Interface (CLI)

If added to `PATH` during installation (or by invoking `primer-designer` directly):

```bash
# Launch the standalone desktop window app (default)
primer-designer

# Start the local web server mode
primer-designer serve

# List or register custom genome & annotation datasets
primer-designer genomes list
primer-designer genomes add --name "Species" --genome a.fa.gz --annotation a.gff3.gz --copy --activate

# Batch design knockout primers (1F–8R)
primer-designer design --marker HTK FG2G33560

# Design complementation point-mutation primers (Mut-F / Mut-R)
primer-designer mutate --gene FG2G33560 --muts 125C>G
```

#### Configuration

To customize design parameters or add additional selectable marker cassettes (e.g., `NAT` / `bar`), copy `config.json.example` to `config.json` in one of the following locations:

- Application directory
- Windows: `%LOCALAPPDATA%\primer-designer\config.json`
- macOS: `~/Library/Application Support/primer-designer/config.json`

#### Build from Source & Testing

```bash
# Run integration tests (including libprimer3 FFI and parity checks)
cargo test --release

# Build release binaries
cargo build --release

# Package macOS Apple Silicon .app / .dmg / .pkg (run on macOS)
bash installer/macos/build_macos_dmg.sh --pkg
```

### 4. Important Notes

- Specificity checking uses a genome-wide 8-mer exact seed scan (0 mismatches in the 3' 8 nt and ≤2 mismatches overall), which is **not** a substitute for BLAST. Verify primer sequences (without overhang tails) in **NCBI Primer-BLAST** before ordering.
- Primary transformant screening relies on the absence of the `5F–6R` amplicon. For long `7F–8R` products, use a long-range high-fidelity polymerase with an extended elongation step.
- When target loci closely neighbor adjacent genes or overlap their UTRs, consider performing RT-qPCR on neighboring genes alongside genetic complementation.

---

## 致谢与参考文献 / Acknowledgements & References

- **原始仓库 / Original Repository**: [HaidonKing/fg-knockout-primer-designer](https://github.com/HaidonKing/fg-knockout-primer-designer)
- **参考文献 / Reference**:
  - Goswami RS. **Targeted gene replacement in fungi using a split-marker approach.** *Methods in Molecular Biology*. 2012;835:255–269. doi: [10.1007/978-1-61779-501-5_16](https://doi.org/10.1007/978-1-61779-501-5_16). PMID: [22183659](https://pubmed.ncbi.nlm.nih.gov/22183659/).

```bibtex
@incollection{Goswami2012SplitMarker,
  author    = {Goswami, Rubella S.},
  title     = {Targeted gene replacement in fungi using a split-marker approach},
  booktitle = {Methods in Molecular Biology},
  volume    = {835},
  pages     = {255--269},
  year      = {2012},
  doi       = {10.1007/978-1-61779-501-5_16},
  pmid      = {22183659},
  url       = {https://pubmed.ncbi.nlm.nih.gov/22183659/}
}
```

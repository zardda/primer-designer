# Primer Designer v3.0

English | [简体中文](README_CN.md)

> **Origin Notice**
>
> This repository is a **Rust v3.0 native `egui` rewrite/refactoring** of [HaidonKing/fg-knockout-primer-designer](https://github.com/HaidonKing/fg-knockout-primer-designer), implementing the fungal split-marker targeted gene replacement primer design strategy (Reference: [Goswami, 2012, PMID: 22183659](https://pubmed.ncbi.nlm.nih.gov/22183659/)).

---

## 1. Origin & Refactoring Highlights

This project is a **Rust v3.0 native `egui` rewrite/refactoring** of the open-source tool [HaidonKing/fg-knockout-primer-designer](https://github.com/HaidonKing/fg-knockout-primer-designer). While preserving exact parity with the original primer design rules and thermodynamic calculations, v3.0 introduces:

- **Pure Rust + Statically Linked `libprimer3`**: Compiles `vendor/libprimer3/` (`primer3 2.4.0` `oligotm` / `thal`) statically via `cc` at build time—eliminating any Python runtime dependency—and provides a pure-Rust fallback via `--backend pure`.
- **Native `egui` Standalone Desktop App**: Built with `eframe` / `egui`, `resvg`, and `rfd` (no WebView2 or WKWebView required), featuring light/dark themes, native CJK font rendering, high-DPI SVG/PNG schematic rendering & zoom preview, and native Save As / Browse dialogs.
- **Custom Genome & Annotation Management**: Bundles *Fusarium graminearum* PH-1 (6 chromosomes, 17,189 genes) by default, and adds GUI, Web UI (`serve`), REST API, CLI, and Rust library interfaces to manage custom FASTA (`.fa` / `.fasta` / `.fna` / `.gz`) and GFF3 / GTF (plain or `.gz`) files.
- **Cross-Platform Packaging**:
  - **Windows x64**: Inno Setup installer (`PrimerDesigner-3.0.0-Windows-x64-Setup.exe`).
  - **macOS Apple Silicon (`aarch64-apple-darwin`)**: `.dmg` & `.pkg` build script ([`installer/macos/build_macos_dmg.sh`](installer/macos/build_macos_dmg.sh)) and GitHub Actions workflow ([`.github/workflows/build-installers.yml`](.github/workflows/build-installers.yml)).

## 2. Key Features

- **Split-Marker Knockout Primer Design (`1F–8R`)**:
  - Automatically designs complete `1F–8R` primer sets flanking the target gene with selectable marker cassettes (built-in `HTK` and `G418`, extensible via `config.json`).
  - Includes genome-wide 8-mer exact seed specificity scanning, schematic diagrams (SVG / PNG export), structured 5-section text reports, and Excel (`.xlsx`) / CSV export.
  - Supports batch gene queries (`FG` / `FGSG` or custom annotation IDs / aliases, separated by spaces or commas).
- **Complementation / Overlap-Extension Point-Mutation Primers (`Mut-F` / `Mut-R`)**:
  - Takes CDS single-nucleotide substitutions (e.g., `125C>G` or shorthand `125G`) to generate equal-length overlap-extension mutation primers, schematic diagrams, and Excel / CSV exports.

## 3. Installation & Usage

### Desktop Application

Download the installer for your platform from [GitHub Releases](https://github.com/zardda/primer-designer/releases):

- **Windows x64**: Download and run `PrimerDesigner-3.0.0-Windows-x64-Setup.exe`, then launch from the Desktop or Start Menu shortcut.
- **macOS Apple Silicon (M-series)**: Download and install `PrimerDesigner-3.0.0-macOS-arm64.dmg` or `PrimerDesigner-3.0.0-macOS-arm64.pkg`.

### Command-Line Interface (CLI)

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

### Configuration

To customize design parameters or add additional selectable marker cassettes (e.g., `NAT` / `bar`), copy `config.json.example` to `config.json` in one of the following locations:

- Application directory
- Windows: `%LOCALAPPDATA%\primer-designer\config.json`
- macOS: `~/Library/Application Support/primer-designer/config.json`

### Build from Source & Testing

```bash
# Run integration tests (including libprimer3 FFI and parity checks)
cargo test --release

# Build release binaries
cargo build --release

# Package macOS Apple Silicon .app / .dmg / .pkg (run on macOS)
bash installer/macos/build_macos_dmg.sh --pkg
```

## 4. Important Notes

- Specificity checking uses a genome-wide 8-mer exact seed scan (0 mismatches in the 3' 8 nt and ≤2 mismatches overall), which is **not** a substitute for BLAST. Verify primer sequences (without overhang tails) in **NCBI Primer-BLAST** before ordering.
- Primary transformant screening relies on the absence of the `5F–6R` amplicon. For long `7F–8R` products, use a long-range high-fidelity polymerase with an extended elongation step.
- When target loci closely neighbor adjacent genes or overlap their UTRs, consider performing RT-qPCR on neighboring genes alongside genetic complementation.

## 5. Acknowledgements & References

- **Original Repository**: [HaidonKing/fg-knockout-primer-designer](https://github.com/HaidonKing/fg-knockout-primer-designer)
- **Reference**:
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

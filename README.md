# Cedryu Controller

[繁體中文](#繁體中文) | [English](#english)

---

## 繁體中文

以 Rust 開發的 Windows x64 向量控制器應用程式（Vector Controller UI），採用 `x86_64-pc-windows-gnu` 靜態連結編譯，免安裝額外執行期環境即可獨立執行。

- **專案網頁**：https://cedryu-dev.github.io/cedryu-controller/
- **最新版本下載**：[GitHub Releases (Latest)](https://github.com/cedryu-dev/cedryu-controller/releases/latest)
- **技術規格文件**：[SPEC.md](./SPEC.md)

### 下載與執行（Windows x64）

1. 前往 [Releases 頁面](https://github.com/cedryu-dev/cedryu-controller/releases/latest) 下載最新的 `cedryu-v*-windows-gnu-*.zip`。
2. 解壓縮至任意資料夾後，直接執行其中的 `.exe` 執行檔即可使用。

### 從原始碼建置（Windows GNU 靜態編譯）

**環境需求**
- Rust 工具鏈（含 `x86_64-pc-windows-gnu` target）
- MinGW-w64 (`x86_64-w64-mingw32-gcc`)

**建置指令（PowerShell）**

```powershell
rustup target add x86_64-pc-windows-gnu
$env:RUSTFLAGS = "-C link-arg=-static"
cargo build --release --target x86_64-pc-windows-gnu
```

編譯完成的可執行檔位於 `target/x86_64-pc-windows-gnu/release/`。

### 授權條款

- 本專案原始碼與發布之執行檔皆依 **GNU General Public License v3.0 或更新版本（GNU GPL-3.0-or-later）** 授權釋出，完整條款請參閱 [LICENSE](./LICENSE)。
- 第三方相依套件與內嵌字型之授權聲明請參閱 [THIRD-PARTY-NOTICES.txt](./THIRD-PARTY-NOTICES.txt)。

---

## English

A Windows x64 vector controller application (Vector Controller UI) written in Rust and statically linked against `x86_64-pc-windows-gnu` for standalone execution without external runtime dependencies.

- **Project Website**: https://cedryu-dev.github.io/cedryu-controller/
- **Latest Download**: [GitHub Releases (Latest)](https://github.com/cedryu-dev/cedryu-controller/releases/latest)
- **Technical Specification**: [SPEC.md](./SPEC.md)

### Download & Run (Windows x64)

1. Download the latest `cedryu-v*-windows-gnu-*.zip` archive from the [Releases page](https://github.com/cedryu-dev/cedryu-controller/releases/latest).
2. Extract the archive to any folder and run the `.exe` binary directly.

### Build from Source (Windows GNU Static Build)

**Prerequisites**
- Rust toolchain with the `x86_64-pc-windows-gnu` target
- MinGW-w64 (`x86_64-w64-mingw32-gcc`)

**Build Commands (PowerShell)**

```powershell
rustup target add x86_64-pc-windows-gnu
$env:RUSTFLAGS = "-C link-arg=-static"
cargo build --release --target x86_64-pc-windows-gnu
```

The compiled executable will be placed in `target/x86_64-pc-windows-gnu/release/`.

### License

- This project is licensed under the **GNU General Public License v3.0 or later (GNU GPL-3.0-or-later)**. See [LICENSE](./LICENSE) for the full license text.
- For third-party crate and embedded font license notices, see [THIRD-PARTY-NOTICES.txt](./THIRD-PARTY-NOTICES.txt).
# Installation

There are two ways to install OPOSSUM: using the pre-built binary packages (recommended for most users) or building it from the source code.

## 1. Pre-built Packages (Recommended)

For the easiest installation, download the latest installer for your operating system from our GitHub releases page:

* **Download:** [OPOSSUM GitHub Releases](https://github.com/opossum-labs/opossum/releases)
* **Available Platforms:**
  * **Windows:** `.msi`, `.exe`
  * **Linux:** `.deb`, `.rpm`, `.AppImage`

Run the installer following the standard procedure for your operating system.

## 2. Build from Source

To build OPOSSUM, you must have the **Rust** toolchain (`rustup` / `cargo`) installed. If you have not installed Rust yet, please follow the instructions on the [official Rust installation page](https://www.rust-lang.org/tools/install).

### System Dependencies (Linux / Debian)

On Debian-based systems (verified on **Debian 13**), install the required build tools and native development libraries up front:

```bash
sudo apt install build-essential cmake pkg-config libfontconfig1-dev libglib2.0-dev \
  libgtk-3-dev libwebkit2gtk-4.1-dev libssl-dev libxdo-dev
```

Installing all `-dev` packages in one step prevents native `-sys` crates (`openssl-sys`, `xdo`, `fontconfig`, `glib`, etc.) from failing one after another across separate build cycles:

* **`pkg-config` errors** (`Package <X> was not found`): install the corresponding `<X>-dev` package (`atk` is covered by `libgtk-3-dev`).
* **Linker errors** (e.g., `rust-lld: unable to find library -lxdo`): install the matching `-dev` package (`libxdo-dev`), even if the `-sys` crate itself compiled.
* **OpenSSL errors** (`Could not find directory of OpenSSL installation`): install `libssl-dev`.

### Get the Code

Clone the repository to get the latest (potentially unstable) version, or download a stable source archive from the releases page.

```bash
git clone https://github.com/opossum-labs/opossum.git
cd opossum
```

### Prerequisites

Before building, some tools need to be installed first. Since the OPOSSUM frontend GUI is based on the Dioxus framework, we need to install the Dioxus CLI. The easiest approach is to install the binary directly using `cargo-binstall`:

```bash
cargo install cargo-binstall
cargo binstall dioxus-cli
```

### Option A: Build Development Version

Use this method if you want to develop or debug OPOSSUM. The executables will be unoptimized (debug build), and the backend and frontend must be run in separate terminals.

### Step 1: Build the CLI

First, build the Command Line Interface tool.

```bash
cd opossum_cli
cargo build
cd ..
```

### Step 2: Run the Backend (Terminal 1)

The frontend requires the REST backend server to be running. In your current terminal, build and run the backend:

```bash
cd opossum_backend
cargo run
```

***Leave this terminal open.***

### Step 3: Run the GUI Frontend (Terminal 2)

Open a new terminal, navigate to the `opossum` directory, and start the Dioxus development server:

```bash
cd opossum_gui
dx serve
```

### Option B: Build Installation Packages

Use this method to create optimized release bundles. The entire bundling workflow is automated via `xtask`:

```bash
cargo xtask bundle
```

This is the **only command required**—no separate `cargo build` is necessary. `xtask` builds `opossum_cli` and `opossum_backend`, stages the binaries, generates the example `.opm` files, and invokes `dx bundle --release`.

Depending on your platform, the final installation packages are written to `target/dx/opossum_gui/bundle/`. On **Linux**, both a `.deb` package and an `.AppImage` are generated:

* `target/dx/opossum_gui/bundle/linux/deb/opossum-gui_<ver>_amd64.deb`
* `target/dx/opossum_gui/bundle/linux/appimage/opossum_gui_<ver>_x86_64.AppImage`

## 3. Build documentation (Optional)

The **OPOSSUM suite** has three main sources of documentation:

1. **The Book:** The comprehensive guide you are currently reading.
2. **Library API Documentation:** For the core Rust library.
3. **REST API Documentation:** For the backend server interface.

---

### 1. 📖 Build the Documentation Book

The book is built using [`mdBook`](https://rust-lang.github.io/mdBook/). This system compiles the Markdown source files into a static, readable website.

1. **Install `mdBook` and `mdbook-katex`:**

   ```bash
   cargo binstall mdbook
   cargo install mdbook-katex
   ```

   `mdbook-katex` renders the formulas; without it, the build stops with an error. On Windows with the MSVC toolchain, its default build needs GCC. Instead, download `x86_64-pc-windows-gnu.zip` from its [releases](https://github.com/lzanini/mdbook-katex/releases) and put `mdbook-katex.exe` on the `PATH`, or build it with `cargo install mdbook-katex --no-default-features --features duktape`, which renders everything the handbook uses but no matrices.

2. **Navigate and Build:**

    ```bash
    cd opossum/doc/book
    mdbook build
    ```

The generated documentation website is located at: **`<target dir>/doc/book/book/index.html`**. You can open this file directly in any web browser.

---

### 2. 🦀 Build the Library API Documentation

The API documentation for the Rust core library is generated using **`rustdoc`**, the standard tool for Rust projects.

1. **Navigate to the Core Library:**

    ```bash
    cd opossum_core
    ```

2. **Generate Documentation:**

    ```bash
    cargo doc --no-deps --features "doc-images"
    ```

    > *The `--no-deps` flag speeds up the process by excluding documentation for dependencies.*

The resulting HTML documentation can be found in your target directory, typically at:
**`<target dir>/doc/opossum_core/index.html`**

---

### 3. 🌐 Access the REST API Documentation

The documentation for the backend's REST API is **automatically served** by the backend application itself when it is running.

1. Ensure the **backend server is running** (e.g., in a separate terminal).
2. Open the following URL in your web browser:
    [`http://localhost:8001`](http://localhost:8001)

Once the page loads, click the **`View API Documentation`** button to see the interactive Swagger UI.

<p align="center">
  <img src="icon.png" width="128" height="128" alt="AdocWeave icon">
</p>

# AdocWeave for Zed

[![CI](https://github.com/KeishiS/adocweave/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/KeishiS/adocweave/actions/workflows/ci.yml?query=branch%3Amain)
[![License](https://img.shields.io/badge/license-MIT-blue)](LICENSE)

AdocWeave adds diagnostics, navigation, completion, and formatting to AsciiDoc documents in Zed.

## Installation

Zed builds this extension from source. [Install Rust](https://zed.dev/docs/extensions/developing-extensions) first. If you use a toolchain without rustup, include the `wasm32-wasip2` target.

1. Install **AsciiDoc** in Zed for language recognition and syntax highlighting.
2. Clone [AdocWeave](https://github.com/KeishiS/adocweave), choose **Install Dev Extension** and select `editors/zed` in the checkout.
3. Open `fixtures/zed/manual.adoc` and trust the test directory after reviewing it. Check for a warning at `==Missing heading space`.

After updating the checkout or switching back to a previous revision, run **Zed: Rebuild Dev Extension**.

## Language Server

The extension runs `adocweave lsp` (AdocWeave 0.51.0 or later). It looks for the executable in this order.

1. The absolute path in `lsp.adocweave.binary.path`.
2. `adocweave` in the environment inherited by Zed.
3. The latest stable AdocWeave release, downloaded automatically.

To select a specific executable, include both its absolute path and the `lsp` argument in your settings.

```json
{
  "lsp": {
    "adocweave": {
      "binary": {
        "path": "/absolute/path/to/adocweave",
        "arguments": ["lsp"]
      }
    }
  }
}
```

See [Installation and updates](https://github.com/KeishiS/adocweave/blob/main/docs/user-guide/release-installation.adoc#zed-installation) to install or verify the executable yourself.

## Development

See [Zed extension development](https://github.com/KeishiS/adocweave/blob/main/docs/developer-guide/zed-development.adoc) for build, test, and manual verification instructions.

## License

Licensed under the [MIT License](LICENSE).

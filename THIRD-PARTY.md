# Third-party software

| Part | Used for | License |
|---|---|---|
| [GPUI](https://github.com/zed-industries/zed/tree/main/crates/gpui), by Zed Industries | [`text_input.rs`](crates/place-app/src/text_input.rs) and [`cache.rs`](crates/place-app/src/cache.rs) are adapted from its examples | [Apache-2.0](licenses/Apache-2.0.txt) |
| [Lucide](https://lucide.dev) | The icons | [ISC, with parts of Feather under MIT](crates/place-app/assets/icons/LICENSE) |

The notices of every Rust library in the app are in [`licenses/DEPENDENCIES.txt`](licenses/DEPENDENCIES.txt), which also goes inside the app. `scripts/update-licenses.sh` writes it again.

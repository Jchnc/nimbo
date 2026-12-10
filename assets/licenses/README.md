# Third-party asset licenses

Nimbo itself is MIT-licensed (see `LICENSE` at the repository root). The bundled
assets below keep their own licenses.

| Asset | Location | License | File |
|---|---|---|---|
| Geist and Geist Mono fonts (v1.9.2, static TTF: Geist Regular/Medium/SemiBold, Geist Mono Regular/Medium) | `assets/fonts/` | SIL Open Font License 1.1 | `Geist-OFL.txt` |
| Lucide icons (`lucide-static` v1.89.0) | `assets/icons/` (all files except `window-*.svg`) | ISC (a few Feather-derived icons are MIT; both texts are in the file) | `Lucide-LICENSE.txt` |

Sources:

- Geist: <https://github.com/vercel/geist-font>, release `v1.9.2`.
- Lucide: <https://github.com/lucide-icons/lucide>, npm package `lucide-static@1.89.0`.

The four `assets/icons/window-*.svg` window-control glyphs are original to this
project and covered by the project MIT license.

When updating an asset, bump the version above and replace the license file with
the one shipped alongside it.

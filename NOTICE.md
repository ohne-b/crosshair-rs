# Third-party notices

crosshair-rs is copyright 2026 ohne-b (OhneB), licensed under
[GNU GPL version 3 with a Game Bar SDK linking exception](LICENSE.md).
Keep the license and copyright notices with copies. Third-party components and
artwork retain their own licenses.

## Rust-derived application logo

The [application logo](assets/logo.svg) adapts the
[Rust logo](https://github.com/rust-lang/rust-artwork/blob/main/logo/rust-logo-gear-only.svg),
owned by the Rust Foundation and licensed under
[CC BY 4.0](https://creativecommons.org/licenses/by/4.0/). Colors were changed and
the `R` was replaced with a crosshair. The [Rust trademark policy](https://rustfoundation.org/policy/rust-trademark-policy/)
applies. This project is not affiliated with or endorsed by the Rust Foundation.

## Designer preview backgrounds

The four wall backgrounds are crops of Valve's
[Counter-Strike 2 screenshots](https://store.steampowered.com/app/730/CounterStrike_2/).
The original artwork belongs to Valve and is outside this project's GPL grant.

- [Mirage](https://shared.akamai.steamstatic.com/store_item_assets/steam/apps/730/ss_bb2af3e83ac0385ff2055f2ab9697cdd83e351b7.1920x1080.jpg)
- [Inferno](https://shared.akamai.steamstatic.com/store_item_assets/steam/apps/730/ss_ef98db5d5a4d877531a5567df082b0fb62d75c80.1920x1080.jpg)
- [Ancient](https://shared.akamai.steamstatic.com/store_item_assets/steam/apps/730/ss_2514675f364079b754b820cbc8b2e7c331d56a26.1920x1080.jpg)
- [Anubis](https://shared.akamai.steamstatic.com/store_item_assets/steam/apps/730/ss_0f8cf82d019c614760fd20801f2bb4001da7ea77.1920x1080.jpg)

## Fonts and icons

- **Manrope:** Copyright 2018 The Manrope Project Authors. Distributed under the
  SIL Open Font License 1.1. The full supplied notice is
  [assets/fonts/OFL.txt](assets/fonts/OFL.txt), also included in the installed
  package as `Licenses/Manrope-OFL.txt`.
  [Upstream project](https://github.com/googlefonts/manrope).
- **Tabler Icons:** Copyright (c) 2020–2026 Paweł Kuna. Distributed under the MIT
  License. The full supplied notice is
  [assets/icons/LICENSE](assets/icons/LICENSE), also included as
  `Licenses/Tabler-MIT.txt`.
  [Upstream project](https://github.com/tabler/tabler-icons).

## Slint and Rust dependencies

The editor uses Slint **1.19.0** under its
[GNU GPL version 3 license](https://github.com/slint-ui/slint/blob/e436f546f71481d786cbc2a74316b1be1ef678c1/LICENSES/GPL-3.0-only.txt).
Slint's other offered license texts remain intact in the bundled upstream
notices. The README retains its public attribution badge.

The unmodified light and dark attribution badges come from
[Slint's official artwork](https://github.com/slint-ui/slint/tree/372cf0ee5577c3dfec309a45e7b778ba4e81b734/logo),
licensed under [CC BY-ND 4.0](https://creativecommons.org/licenses/by-nd/4.0/).

Every package contains `Licenses/third-party-rust.md`, generated from the exact
locked dependency graph for its target platform. It lists
crate versions, declared license expressions, repositories/source links and the
full supplied license files, including build dependencies. Development-only and
unreachable platform dependencies are excluded. The file preserves upstream
copyright statements rather than inventing generic authorship. Source packages
are linked by exact version. Packaging fails when required material is missing;
reviewed overrides must identify an exact crate version and original source.

The engine uses SDL 3 through the Rust `sdl3` crate for gamepad input. The
bundled notices include SDL's zlib license and the license files for its
embedded HIDAPI and yuv2rgb code. [SDL source](https://github.com/libsdl-org/SDL).

The Linux AppImage includes the [Type 2 runtime](https://github.com/AppImage/type2-runtime/tree/20251108).
Its MIT license is included in `Licenses/AppImage-runtime.txt`.

## Game crosshair codes

The Rust importers use format references and test vectors from the following
MIT-licensed projects.

- [csgo-sharecode](https://github.com/akiver/csgo-sharecode), Copyright (c) 2017-present AkiVer.
- [cs2-crosshair](https://github.com/setposgg/cs2-crosshair), Copyright (c) 2026 setpos.gg.
- [node-valapi](https://github.com/valapi/node-valapi), Copyright (c) 2024 Ing Project.
- [crosshair-codes](https://github.com/genesy/crosshair-codes), Copyright (c) 2023 Gene Sy.

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.

## Microsoft components

The Game Bar host uses **Microsoft.Gaming.XboxGameBar 7.3.2607010**. The package
includes Microsoft's unchanged SDK runtime files and its complete supplied
`Microsoft.GameBar.LICENSE.txt`. These remain under the
[Microsoft Game Bar SDK terms supplied with that NuGet version](https://www.nuget.org/packages/Microsoft.Gaming.XboxGameBar/7.3.2607010),
not the project GPL license. The additional permission in LICENSE.md permits
linking and distributing the Game Bar host with this SDK. The SDK terms cover distributable code and its distribution
requirements, restrictions, Microsoft services and data collection. Xbox Game
Bar and Windows themselves are separate Microsoft products.

The offline installer includes the unchanged, Microsoft-signed
**Microsoft.VCLibs.140.00**, x64 **14.0.33519.0**, framework. It is acquired from
the Microsoft Visual Studio 2022 CRT Appx redistributable **14.44.35208** with
pinned package hashes. This framework and the Microsoft C++ runtime portions of
the native host remain subject to the applicable Microsoft Visual Studio license
terms. Microsoft's
[Visual Studio 2022 redistribution list](https://learn.microsoft.com/en-us/visualstudio/releases/2022/redistribution#universal-windows-apps-and-windows-store-apps)
identifies the retail VCLibs Appx as an unmodified redistributable for sideloaded
Universal Windows applications. Redistribution rights depend on the distributor's
validly licensed development tools and the applicable terms; this notice grants
no additional rights over Microsoft components.

The C++/WinRT projection tool **2.0.250303.1** is a build dependency under the
[C++/WinRT MIT License supplied with that NuGet version](https://www.nuget.org/packages/Microsoft.Windows.CppWinRT/2.0.250303.1).
Its supplied license is included as `Licenses/CppWinRT-LICENSE` when packaging.
Windows API use does not imply Microsoft endorsement of crosshair-rs.

## Maintenance tools

Node maintenance dependencies are pinned in `scripts/package-lock.json`; their
own package licenses apply. The release runner uses the upstream
[Minisign 0.12 tool](https://github.com/jedisct1/minisign/tree/0.12) to sign
artifacts. The release download includes its unchanged Windows verifier, with
the ISC notices for Minisign and its Libsodium dependency in
[Minisign-LICENSE.txt](assets/licenses/Minisign-LICENSE.txt). The verifier runs
only during initial installation; the app has its own Rust verifier. Maintenance
tools and private signing keys are not bundled into the installed application.

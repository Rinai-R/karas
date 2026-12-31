# Grammars

Languages that syntect doesn't come with. `crates/karas-gpui/build.rs` turns every `.sublime-syntax` file here into the data the app reads, so nothing generated is kept in the repository: change a file or add one, and build.

| File | From |
| --- | --- |
| `TypeScript.sublime-syntax` | [bat](https://github.com/sharkdp/bat/blob/8e3bc87e67a7b4f84b3e23a3a1e7de32dd0ab274/assets/syntaxes/02_Extra/TypeScript.sublime-syntax) at `8e3bc87e` |
| `TypeScriptReact.sublime-syntax` | [bat](https://github.com/sharkdp/bat/blob/8e3bc87e67a7b4f84b3e23a3a1e7de32dd0ab274/assets/syntaxes/02_Extra/TypsecriptReact.sublime-syntax) at `8e3bc87e`, where it is called `TypsecriptReact` |

Both are used as they are there. bat converted them from the `.tmLanguage` files in Microsoft's [TypeScript-Sublime-Plugin](https://github.com/microsoft/TypeScript-Sublime-Plugin/tree/ba45efd058df5111837e30fb9598cfc8cbd51095) at `ba45efd0`, and added the extensions `.mts` and `.cts`.

- The grammars are Copyright (c) Microsoft Corporation, under the Apache License 2.0 in [`LICENSE-TypeScript.txt`](LICENSE-TypeScript.txt).
- What bat changed is Copyright (c) 2018-2021 bat-developers, under the MIT License or the Apache License 2.0.

To update them, take both files from a newer bat and change the commits above. `package-macos.sh` puts the notices into the app.

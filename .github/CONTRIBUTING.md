# Contributing to Karas

Report security vulnerabilities privately, as described in [`SECURITY.md`](SECURITY.md).

Set up and build the app with the steps in [`native/karas-gpui`](../native/karas-gpui/README.md). Before opening a pull request, run the tests from that directory:

```bash
cargo test -p karas-core -p karas-gpui
```

- Keep each change to one clear improvement or fix.
- Try interface changes in the running app, in light and dark mode.
- Follow the rules in [`docs/design.md`](../docs/design.md). Open an issue before changing a layout.
- Add interface text in English and Simplified Chinese.

## Screenshots

A pull request that changes what the user sees must have before and after screenshots in its description. That goes for layout, colors, text, icons and motion, on the desktop and on the phone, however small the change.

- Put them side by side, "before" from the commit the branch starts from. Both show the same view with the same data, at the same size and in the same theme.
- Show light and dark mode, and each state that changed, such as hovered, folded or empty.
- For something new, "before" is the place where it now is. For motion, add a GIF of each.
- Use demo data only, never real conversations, names or paths. Pictures from the end-to-end tests in `target/e2e` are fine.
- If the interface changes again in review, replace the pictures.
- If nothing visible changes, write "No visible change" instead.

Drag the pictures into the description, or push them to a folder named after your branch on the `pr-assets` branch and link them by commit, so that they stay as they are:

```markdown
| | Before | After |
|---|---|---|
| Dark | ![Before, dark](https://raw.githubusercontent.com/Rinai-R/karas/<commit>/<branch>/before-dark.png) | ![After, dark](https://raw.githubusercontent.com/Rinai-R/karas/<commit>/<branch>/after-dark.png) |
| Light | ![Before, light](https://raw.githubusercontent.com/Rinai-R/karas/<commit>/<branch>/before-light.png) | ![After, light](https://raw.githubusercontent.com/Rinai-R/karas/<commit>/<branch>/after-light.png) |
```

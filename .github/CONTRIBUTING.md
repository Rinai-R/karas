# Contributing to Karas

Report security vulnerabilities privately, as described in [`SECURITY.md`](SECURITY.md).

Set up and build the app with the steps in [`native/karas-gpui`](../native/karas-gpui/README.md). Before opening a pull request, run the tests from that directory:

```bash
cargo test -p karas-core -p karas-gpui
```

- Keep each change to one clear improvement or fix.
- Try interface changes in the running app, in light and dark mode, and attach before and after screenshots with demo data only.
- Add interface text in English and Simplified Chinese.

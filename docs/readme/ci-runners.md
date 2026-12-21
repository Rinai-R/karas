# CI runners

The [CI workflow](../../.github/workflows/ci.yml) runs the `verify` job on GitHub’s `ubuntu-latest` runner. Pull requests trigger this job. Pushes to `main` and `feat/**` also trigger it, and maintainers can start it manually.

The job installs dependencies, checks the web and Node projects, verifies localization catalogs and runs lint and code quality checks. Its final step runs the targeted Vitest suites listed in the workflow. Run additional tests locally for code outside that list.

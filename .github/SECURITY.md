# Security Policy

**Please do not report exploitable vulnerabilities in public issues, pull requests or discussions.**

If [private vulnerability reporting](https://github.com/Rinai-R/karas/security) is available, use **Security → Report a vulnerability**. Otherwise, contact a maintainer privately before sharing details. Hardening suggestions and other bugs can go in a normal issue.

Include:

- The Karas version or commit, and your macOS version
- Steps that reproduce the problem on the latest `main`
- Who the attacker is, what access they start with, and what they gain

## Scope

Karas runs terminals and coding agents with your user's permissions, through `herdr-core`.

**In scope:** a web page, link, agent reply, transcript or repository gaining access it should not have, such as running commands you did not start or reading credentials.

**Out of scope:** anything that requires already running code as the same local user, and vulnerabilities in agent CLIs, `herdr-core` or other dependencies, unless Karas makes them worse.

Fixes land on `main`. There is no bug bounty.

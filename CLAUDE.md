# Sail

## Changes go through pull requests

`main` is protected: never commit or push to it directly.

- Start every new feature or bug fix on a new branch from the latest `main`
  (`git fetch origin && git switch -c <branch> origin/main`), and open a new
  pull request for it. One feature or fix per branch and per pull request.
- Once a pull request has been merged, its branch is done. Further work starts
  on a new branch from `main` again, never on the merged one.
- CI (`.github/workflows/build.yml`) runs `make check` (fmt, clippy, tests) on
  every push. Run `make check` before pushing.
- Commit messages follow the history: `feat:`, `fix:`, `chore:`, `ci:`,
  `docs:`, then what changes for the user in plain words.

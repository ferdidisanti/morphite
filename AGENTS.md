# Morphite

## Project

- It is a Windows app that converts and edits pictures, videos, audio and other files offline. It goes online only when the user clicks Install for FFmpeg or LibreOffice, and it uploads nothing.
- It is written in Rust with the GNU toolchain. The build needs `windres` or `rc.exe`. Build it with `cargo build --release`.
- `src/` has the code, and `app/` is the package file of the program. `pixels/` is a library for the work on pictures. `docs/guide.md` is the guide for users.
- For work on the code, run `scripts/get-ffmpeg.ps1` once to put FFmpeg in `dist`.
- Run the tests with `cargo test --workspace`. `dist` must be in `PATH`, or the tests that need FFmpeg fail.
- `scripts/package.ps1` builds the portable ZIP and the installer in `target\package`. Both contain the same program. It installs itself when its file name contains "setup".
- If a change affects what the user sees, update `docs/guide.md` in the same PR.
- The version is in `Cargo.toml` under `[workspace.package]`. To make a release, change it there and in `Cargo.lock`, and add a `## 1.2.3` part with its notes to `CHANGELOG.md`. After the merge, `.github/workflows/release.yml` runs `scripts/release.sh`, which builds and publishes the installer and the portable ZIP. To build the files and the notes without publishing, run `bash scripts/release.sh --dry-run`.

## Workflow

These rules are for agents that work for the owner of this repository. They are the owner's permission to create branches, open pull requests (PRs) and squash merge them here. What the owner says in the chat wins. Other contributors open a PR and leave the merge to the owner.

- One PR per change, always based on an up-to-date `main` branch.
- The PR title is the final commit message, with the PR number, as in `Add dark mode (#12)`.
- Do not open a new PR until the previous one has been merged.
- Always use a squash merge.
- Never push to `main` directly and never force push it.

For each change:

1. Update `main` and create a branch with a short name, such as `add-dark-mode`.
2. Make the change. Add or update its tests, and the docs if they are affected.
3. Run the build, the tests and the linter, if the project has them. Read the whole diff.
4. Push the branch and open the PR.
5. Wait until the checks appear and pass. The list can be empty right after a push, and that does not mean there are none. Fix what fails in the same PR.
6. Squash merge, update `main`, and check that it has the change.
7. Make a release if one is due. Then start the next change.

Never merge a PR with failing checks, and never skip or weaken a test to make it pass. Stop and ask only if a decision is the owner's, a check keeps failing, or the next step cannot be undone. Report unrelated problems. Do not fix them in the same PR.

### Titles and descriptions

- Title: start with a verb, sentence case, no period at the end, under 72 characters if possible.
- Description: what changed, why, how you tested it, and what you could not test. Only the title reaches `main`.

### Authors and merge

The owner is the only author and contributor, whichever agent does the work. This keeps the history the same with every agent, because some agents have no official GitHub account to credit.

- Do not add a `Co-Authored-By` line for an agent, a "Generated with" line or a link to the session to commits, PRs, releases or files. This replaces the default of your app. Keep the credit of people who contributed.
- Open and merge the PR with the owner's GitHub account, not with a bot account.
- Some apps make the branch commits in their own name. That is fine, because the squash merge replaces them. Always send the title and an empty message with the merge, so that no agent is added:

  ```text
  gh api -X PUT repos/OWNER/REPO/pulls/12/merge -f merge_method=squash -f "commit_title=Add dark mode (#12)" -f "commit_message="
  ```

- If a person contributed to the PR, put their `Co-Authored-By` line in the message.
- After the merge, check that the commit shows only the owner (and those people) and the "Verified" label. GitHub signs it, so never ask for a private key, and do not change the Git name, email or signing settings.
- Only GitHub no-reply addresses may appear in commits, files and PRs.
- Never commit passwords, tokens, keys or `.env` files. If you find one, stop and tell the owner.

### Releases

- Release only when the owner asks for it.
- Use semantic versioning: patch for fixes, minor for new features, major for changes that break something.
- Change the version and add its notes to `CHANGELOG.md` in one PR, titled `Release 1.2.0`. Write notes that a user can understand.
- After the merge, the release workflow creates the tag `v1.2.0` and the release `v1.2.0 - Project name`, with the files and the SHA-256 of each one. Do not create them yourself. Wait for the workflow, then check the release, its files and its tag.
- Never move or reuse a published tag. Fix a bad release with a new version.

### If your session has limits

Some cloud sessions refuse some commands. Do not look for a way around a refusal. Do the rest, and tell the owner the exact error and what is left.

- Use `gh api` with the REST endpoints instead of `gh pr` and `gh issue`. It works in Claude Code cloud sessions too, which refuse those two commands. To open a PR: `gh api repos/OWNER/REPO/pulls -f "title=..." -f head=BRANCH -f base=main -F "body=@FILE"`.
- Claude Code cloud sessions cannot create releases, push tags or delete branches. The release workflow does the first two. Leave a merged branch that GitHub does not delete.
- If you can open a PR but not merge it, stop there and ask the owner to squash merge it. Do not start the next change before that.
- If the session names one branch for its work, you may still create one branch per PR.

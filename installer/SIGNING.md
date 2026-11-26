# Code signing with SignPath Foundation (free for open source): how to apply

Not applied yet. Rules checked on 2026-11-27 at https://signpath.org/terms.
What you get: releases signed with a certificate issued to "SignPath Foundation", so
Windows SmartScreen stops showing "Windows protected your PC" once the signature builds
reputation. Free, no USB token; signing happens from GitHub Actions.

## Before applying (they check these)
1. **Public repo + a first release.** They only sign a project that is "already released in
   the form that should be signed", and they want a verifiable reputation. So push the repo,
   tag `v0.1.0`, let `release.yml` publish an unsigned release, and let people use it first.
2. **Licence:** GPL-3.0 for all of PanelForge (OK: OSI-approved, no dual licensing).
   No proprietary parts: LHM (MPL-2.0), PresentMon (MIT), PawnIO (GPL-2.0+) are all open source.
3. **MFA on GitHub** for every team member (and later on SignPath).
4. **Code signing policy on the README** (and the release page). Add this section:

   ```markdown
   ## Code signing policy
   Free code signing provided by [SignPath.io](https://signpath.io), certificate by
   [SignPath Foundation](https://signpath.org).
   Committers and reviewers: [ksoboh](https://github.com/ksoboh)
   Approvers: [ksoboh](https://github.com/ksoboh)
   Privacy policy: This program will not transfer any information to other networked
   systems unless specifically requested by the user or the person installing or operating it.
   ```
5. **Version info in the exe:** every signed file must carry product name "PanelForge" and the
   same product version per build (Core: add a Windows version resource to `panelforge.exe`
   and `PanelForgeLhm.exe`, e.g. with `winresource` / csc `/win32res`; Inno sets it on the setup).
6. **"Announce system changes":** the setup installs the PawnIO driver and a logon task
   with highest rights. The README's Install section says so; be ready to show that.

## Apply
1. Go to https://signpath.org/apply and fill in the form: project name, repo URL,
   homepage (the GitHub repo), a description ("live hardware stats on USB smart screens"),
   the release URL, and the files to sign.
2. Wait for their review (they check reputation and the rules above). They create a
   SignPath.io organisation for the project and invite you.

## After approval (wire it into release.yml)
1. In SignPath.io: install the SignPath GitHub app on the repo, create a project
   `PanelForge` with an artifact configuration that signs:
   `PanelForge-Setup.exe` and, inside the zip, `panelforge.exe` + `lhm\PanelForgeLhm.exe`.
   Only our own files: PresentMon.exe, the LHM DLLs and PawnIO_setup.exe are upstream and
   must not be signed with our certificate (they may ride along unsigned/as-is).
2. Add the repo secret `SIGNPATH_API_TOKEN` (a CI user token from SignPath).
3. In `release.yml`, after "Package": upload the unsigned files with `actions/upload-artifact`,
   then `signpath/github-action-submit-signing-request` (organization id, project slug,
   signing policy slug `release-signing`, `wait-for-completion: true`), then attach the signed
   output to the release instead of `dist\`.
4. Every release then waits for a manual approval click in SignPath (their rule).

Order matters for the zip: sign `panelforge.exe` before zipping and before Inno builds the setup,
then sign the setup itself. Simplest: one SignPath request for the `dist\PanelForge` folder, then
build zip + setup from the signed folder, then a second request for the setup.

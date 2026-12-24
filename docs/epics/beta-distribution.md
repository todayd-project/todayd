# Epic: Distribution

Status: planned with the developer, 2026-11-22; nothing built. Beta epic J: SHIP-1 and SHIP-5 in wave 1, the rest in wave 2 (`progress.md`, The beta).

## Goal

An invitee installs the app on each of their devices from a link, and gets its updates without me.

## What is there

- Android: a signed release built and installed over USB (`scripts/android-release.sh`, `areas/android.md`).
- Linux: `pnpm tauri dev` and what `pnpm tauri build` makes, never given to anyone.
- The desktop's icon is still Tauri's default (`progress.md`, Known gaps).

## Stories

### SHIP-1 The iPhone app to testers

Status: to do

TestFlight. Testers outside my own team go through Apple's beta review, which wants a privacy policy (SHIP-5) and the questions on encryption answered.

Done when: an invitee installs from their invitation and gets the next build by itself.

### SHIP-2 The Android app to testers

Status: to do

Play's closed testing, or the APK from a link (Q1). The release key and its backup are already there.

Done when: an invitee installs it and gets the next build.

### SHIP-3 The Mac app, and its updates

Status: to do

The signed, notarized download of `beta-macos.md` (MAC-6), and an updater.

Done when: an installed app takes a new release without a download by hand.

### SHIP-4 Linux for others, or not

Status: to do

Whether invitees get a Linux build at all (Q2); if so, in which form and how it updates.

Done when: decided, and built if yes.

### SHIP-5 The pages the stores and Google ask for

Status: to do

A privacy policy and terms at the domain: what the promise covers and what it doesn't (`areas/private-pod.md`), no reset, what the model provider sees, how to delete an account.

Done when: the pages are up, and the developer has read them.

### SHIP-6 The app's face

Status: to do

The desktop's icon, the stores' listings and screenshots, one page at the domain that says what this is and where to get it.

Done when: each store's listing is complete.

### SHIP-7 Releases in step

Status: to do

One version across the apps and the pod's image, built the same way each time, with the measurements a release accepts (`beta-trust-chain.md`, TRUST-3).

Done when: a release of every app is made from one command or one pipeline run.

## Open questions

- **Q1 Play's closed testing or a plain APK.** A new personal Play account must run a closed test with a set number of testers for two weeks before it may publish more widely: to read before choosing.
- **Q2 Linux for invitees.**
- **Q3 The law.** Korean law on personal data and on encryption hasn't been looked at.

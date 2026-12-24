# Epic: Data that outlives updates

Status: planned with the developer, 2026-11-22; nothing built. Beta epic F, wave 1 (`progress.md`, The beta). Needs nothing; to be done before anyone else's journal matters.

## Goal

An invitee's journal, and an app they haven't updated, both survive every change I make to the pod; and nothing done on the host's side can lose their pod's copy for good.

## Why now

Until now there was one user and no older build: a format changed, the data was converted once, the old code deleted. That ends with the first invitee. It is the one beta epic that can't be done late.

## What is there

- One-time conversions with their run done, waiting to be deleted (`progress.md`, Next).
- A known gap: an app newer than its pod's image fails to set a password and then stops syncing (`areas/private-pod.md`, "My password, as built").

## Out of scope

- Rolling a new image out under running sessions (`beta-trust-chain.md`, TRUST-4).
- Re-encrypting under a new journal key (decided against, 2026-11-20).

## Stories

### KEEP-1 Formats with a version

Status: to do

What the pod keeps (a journal's manifest, indexes and packs, the keyring, the catalog of its other files), what a journal carries (`.todayd.json`, `.todayd/`) and what a device keeps (the pod's file, sync states, secrets) each say their version. A pod reads the versions before its own and writes its own; a conversion stays in the code until no copy needs it.

Done when: a journal kept by today's image opens under a later one whose formats changed, by a test that holds the old bytes.

### KEEP-2 An app and a pod of different ages

Status: to do

Store apps update slowly and a pod updates when I say. Each tells the other its version; an app behind by a stated span still works, and one too old, or newer than its pod, is told so in words rather than failing somewhere.

Done when: the last release's app syncs with a newer pod, and a mismatch outside the span is said plainly on the device.

### KEEP-3 Nothing deleted for good from the host's side

Status: to do

How the bucket is set up for it is the operator's side, kept with the closed docs.

### KEEP-4 A restore, tried

Status: to do

Bringing an account's objects back to an earlier state. The pod refuses a copy older than a device saw, which is exactly what a restore is: its owner needs a way to accept it knowingly (Q2).

Done when: a pod whose objects were damaged on purpose is brought back and its devices go on, losing nothing they hold.

### KEEP-5 The one-time code deleted first

Status: to do

The conversions listed in `progress.md` (Next) go before any invitee's pod exists, so the first versioned formats are today's.

Done when: they are gone and the tests pass.

## Open questions

- **Q1 How long old versions stay**, and what that costs at ten times a journal's size.
- **Q2 Who restores.** The operator can put objects back but can't read them or know which state is good; the owner knows but has no tool. And what a device is shown when its pod went back.
- **Q3 The span** an old app keeps working for (KEEP-2): by time or by releases.
- **Q4 A device's own files**: converted at the app's start, or read in both forms.

# Epic: Delete a journal from the pod

Status: a placeholder (2026-11-20), for the developer to design later. Nothing built.

## Goal

A journal I no longer want can be deleted from the pod from the app, not only unticked on each device.

## Where it stands

- The app deletes nothing from a pod (`done/pods-and-journals.md`, decision 7). Unticking takes this device's copy away; the pod keeps the journal.
- The pod's command line takes a journal off a pod that keeps its journals in folders: `todayd-pod journal remove <id>` (`journals::remove` in `pod/src/journals.rs`). It goes off the pod's list, and its folder and data move to `.removed/`, kept until deleted by hand.
- A private pod keeps its journals in S3 (`areas/private-pod.md`): no removal exists for that store, from the app or the command line.

## Open questions

1. **Where in the app.** Likely beside the ticks under Pod (`areas/journals.md`), asked once, the journal named.
2. **What it removes.** Straight away, or kept a while (as `.removed/` is), and how long; whether the pod's history and its GitHub export go with it.
3. **The pod's side.** A new route, and its version for the S3 store (the private pod's objects, its prompts log and usage lines naming the journal).
4. **Other devices that have it ticked.** What their syncs do once it is gone (today a sync of a journal the pod doesn't have fails), and what they say: unticked by themselves, the folder kept or deleted, a line saying why.
5. **Who may.** Any paired device, or only with the private pod's password asked again.

## Stories

To come, once the design is settled.

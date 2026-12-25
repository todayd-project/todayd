# The pod's manifest and invitations

What a pod is, as a device keeps it and as one device hands it to another. Designed with the developer and built on 2026-11-20 (late): the two kinds of pod had two files and two codes, each a picture of how that kind was built. Code: `core/src/sync/pods.rs` (the file), `core/src/attest/code.rs` (the invitation), `core/src/attest/session.rs` (`Config`, a session's view of a private pod), `src-tauri/src/private.rs` (the commands).

## Three parts

1. **The pod's description**: its name, its address, and how a device reaches and trusts it. The same on every device, with nothing secret in it.
2. **This device's place on it**, once paired: the name the pod knows the device by, and an id.
3. **An invitation**: the description and one way to join.

The kinds of pod differ in one field, `access`. The app asks what a pod's access is; it no longer finds a private pod by comparing addresses of two files.

## The file: `pod.json`

In the app's config folder, one per device (one pod per device, `epics/done/pods-and-journals.md`). An ordinary pod (the cloud pod on GCP is one: where it is hosted isn't said):

```json
{
  "version": 1,
  "pod": { "name": "pod.example.ts.net", "address": "https://pod.example.ts.net", "access": { "kind": "direct" } },
  "device": "laptop",
  "id": "p_1a2b3c4d"
}
```

A private pod:

```json
{
  "version": 1,
  "pod": {
    "name": "test",
    "address": "https://test.pods.todayd.example",
    "access": { "kind": "aws-nitro", "host": "http://<host>:7540", "prefix": "desktop", "images": ["<PCR0 hex>"], "devices": "<PCR5 hex>" }
  },
  "device": "phone",
  "id": "p_5e6f7a8b"
}
```

- `version`: 1. A file of another format is taken as none.
- `pod.name`: what settings shows after "POD". A private pod's is its name on its host; an ordinary pod's is its address's host.
- `pod.address`: where the pod's API is, written for both kinds.
- `pod.access.kind`: `direct` (over TLS to its address, trusting whoever runs it) or `aws-nitro` (a private pod: an AWS Nitro Sandbox started by its host's session service and checked by its attestation, `areas/private-pod.md`).
- `aws-nitro`'s own fields: `host` (the session service of a pod asked of its host) or `control` (a hosted pod's control plane, `https://api.<domain>`, asked by a signed ask: `epics/beta-path.md`, PATH-7; its `address` is then `https://<name>.<domain>`, a real name, and it has no `host`), `prefix` (the pod's place in the S3 bucket), `images` (the good images, PCR0), `devices` (PCR5).
- `device` and `id`: absent until the device is paired. A private pod can be described before that: its password isn't entered yet, and the unlock pairs the device.
- **The secrets are not in the file**: the device's token is in `secrets.json` under `pod.token.<id>`; a private pod's password is in the OS's keychain (`private-pod-password.<name>`; on the phone a file sealed by the Android Keystore).
- Leaving a pod (Disconnect…, Switch pod…) deletes the file whole, with the token. The password stays in the keychain, but on an iPhone, where it goes too (2026-12-25): the phone may be lent, and nothing else shows or removes an app's Keychain entry. An app deleted there leaves its entries behind, so its first start on a phone lets go of any it finds.

## The invitation

What Add a device… shows as a QR code, what the phone's camera takes ("Scan a pod's code"), and what Load from a file… reads on a computer. As text, `todayd-pod:` and JSON; a file is the JSON alone.

```json
{ "version": 1, "pod": { …the description… }, "join": { "code": "K7QM-4TXP" } }
```

`join` is one of:

| `join` | For | Lasts |
|---|---|---|
| `{"code": "…"}` | an ordinary pod: a pairing code, made when the QR code is shown | once, for the code's minutes |
| `{"token": "tdp_…"}` | an ordinary pod: a device's token, in a file made by hand | until removed on the pod |
| `{"password": "…"}` | a private pod: my password | for good: whoever has this invitation holds the journal |
| absent | a private pod, in a file for a computer whose keychain already has the password | |

**Where a computer keeps such files:** `~/.config/todayd/pods/`, one invitation per pod, named by the pod (`amber-otter.json`). Load from a file…'s picker opens there, and the app makes the folder if it isn't there (the developer, 2026-11-20). To consider: the form listing the pods found there by name, one press each, in place of the picker.

An invitation is checked whole before anything changes (`Invitation::parse`, `pod_check_code`): its format, the description, and that the way to join fits the access.

## Decisions

- **`access.kind` names the mechanism, `aws-nitro`, not a general "attested"** (2026-11-20). There is one confidential platform to draw a shape from; a common shape across platforms would be a guess. Its fields are Nitro's own (PCR0, PCR5). Another platform is another kind with its own fields. The app still says "private pod": that is the promise, and the kind is how it is kept.
- **`id` stays in the file.** It names the device's token and the pod in every journal's sync state (`sync/state.rs`). Dropping it for the pod's address was weighed and left: it would mean rewriting each journal's sync state on every device, the day a sync fault emptied a journal on the pod.
- **`prefix` stays in `aws-nitro`.** The device hands the pod its place in the bucket at the unlock (`session.rs`, `Place`); the host's grant has the bucket and the region but not the prefix. It leaves the file once the host's session service says it.
- **A private pod's address is still decided by its name** (`https://<name>.pods.todayd.example`: the host's router finds the sandbox by it). It is written in the file like any pod's, and a description whose address isn't that is refused.
- **The keychain's entries are named by the pod** (`private-pod-password.<name>`, and `-next` and `private-pod-key` likewise; on the phone the sealed files; `OsKeychain` in `src-tauri/src/private.rs`). Built the same night, when the second private pod was made: under one name for whichever pod, a new pod found the old pod's password, was offered Replace… in place of Make a password…, and couldn't be set up. Leaving a pod keeps its entry, so going back needs no typing, and Load from a file… with no way to join still opens a pod whose password is kept. The laptop's entry for `test` was copied to its new name by hand; the Fold's wasn't (it goes to the new pod by a scan, which carries the password).
- **No reader of the old files.** `pods.json` and `private-pod.json` were converted once, by hand, on the developer's laptop and phone (2026-11-20); the old two codes (`todayd-code:`, and `todayd-pod:` with an address and a code) and the old file shape for Load from a file… are gone.

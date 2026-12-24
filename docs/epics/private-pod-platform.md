# Epic: The private pod's platform

Status: in progress (created 2026-11-17 with the developer; PP-A1 to PP-A3 done by 2026-11-18 but for the EIF tool, which waits on AWS; PP-A5, a smaller embedding model, looked into 2026-11-19: the model stays as it is). First of three epics for a 0.1 prototype of the private pod (`areas/private-pod.md`); the others are `private-pod-store.md` (alongside this one) and `private-pod-sessions.md` (after both).

## Goal

My pod runs as a confidential Nitro Sandbox on a Graviton instance in AWS Seoul, and a client checks what it is before trusting it. The prototype is to find out whether the design holds in practice and what we haven't thought of, so every story ends in a number or a yes or no, written down here.

One host, one user (me), the test journal only. My real pod stays on GCP.

## Order across the three epics

Riskiest unknowns first; the store runs alongside because it needs no AWS host.

1. PP-A1, the AWS host by hand.
2. PP-A2, the pod booting as a sandbox: the largest unknowns (the kernel, the image's size, arm64). If it fails or is too slow, the design changes before anything else is built. Its numbers settle Q2 (initrd or dm-verity).
3. PP-A3, the attested connection. PP-A4, the pool, is put off (the developer, 2026-11-17): a session boots its sandbox cold, and the pool is built only if PP-A2's cold boot is too slow to live with.
4. The store's Q1 designed (how S3 sits with the pod's store; to be discussed later, the developer, 2026-11-17), then PP-B1, on this computer.
5. PP-C1, one real session (the key in the app: confirmed 2026-11-17).
6. How the agent's code is kept from the key is decided (`private-pod-sessions.md`, Q1), then PP-C2, a week of use.

## Out of scope

- Reproducible builds and publishing the hash: the good hash is pasted in by hand.
- More than one host, more than one customer, sign-up.
- Firecracker's jailer.
- Moving my real pod.

## What is reused

From `epics/done/hosted-pod.md` (HOST-1): the scripts in `pod/aws-nitro/` (`build.sh`, `host-setup.sh`, `nitro-pod`), our init (`pod/aws-nitro/init/`) and the guests' network rules (`pod/aws-nitro/rules.nft`). They were written for KVM on this laptop; the sandbox backend runs only on EC2, so this epic's build-and-try loop is on the AWS host.

## Stories

One story per journey. Status values: done, partly done, to do.

### PP-A1 Set up my AWS host (manual)

Status: done (2026-11-17)

What was found, on the host itself:

- **Seoul has it, on Graviton.** An `m8g.large` (2 cores, 8 GiB, on demand at $0.11034 an hour, about $80 a month if never stopped; the developer's pick over `m7g.large` at $0.1003 and over Spot at about $0.02) launched in `ap-northeast-2d` with `--enclave-options Enabled=true`: instance `<instance id>`, a 30 GB gp3 disk, no instance profile, an SSH key of its own. The kernel is `6.18.62-127.179.amzn2023`.
- **The pool**: `nitro_enclaves.mempool=4G@0` gave "4096 MiB reserved in 16 region(s)"; `/dev/nitro_enclaves` is `root:root 0660`. Slots: 4 now, 10 at most on this size (the docs' 896 is for a large parent). `cpu_pool/total` is 1: without `cpu_overcommit` one core is left for sandboxes.
- **Firecracker 1.18.0** for aarch64, its sha256 checked, in `/usr/local/bin`.
- **A sandbox boots in both modes** from the EC2 guide's example (the parent's own kernel as the guest's, a dracut initrd of 8 MB, 1 vCPU, 512 MiB, `debug_mode`): the guest's init ran 1.1 s after the kernel started, in direct and in confidential mode alike.
- **In confidential mode the guest has `/dev/nsm`** (attestation) and a hardware random source from it (`nsm-hwrng`); the CPU has `rng`, and the kernel's generator is seeded at 0.0 s. In direct mode there is no `/dev/nsm`. This answers Q1 and Q3.
- **The guest's memory**: 512 MiB given, about 440 MiB seen by the guest (`MemTotal` 448,900 kB).
- **The docs were right** in every step followed; the one thing they don't give is an arm64 example, and none was needed beyond the AMI's name.
- **The way in is Tailscale** (the developer, 2026-11-17, as for the GCP pod): the host is in the tailnet (Tailscale 1.104.7 from its Amazon Linux repo; its key expires after six months unless expiry is turned off in the admin console), reached by plain SSH with the key above. The host's security group has no inbound rule: the public address, which changes at each start and costs $0.005 an hour while running, is only the way out. It was first set up with SSH open to this computer's public address; closed the same day. Not taken: no public address at all (a NAT gateway is about $45 a month). PP-A3 will open one public port for apps.
- **The host has a role since 2026-11-18** (the developer's choice, for the store), with its instance profile of the same name, allowed to read, write and delete objects in the store's one bucket and nothing else (`s3:ListBucket` on it too, so that a missing object is "not found" and not "denied"). So the launch's "no instance profile" no longer holds: the parent now has credentials at the metadata address, which `rules.nft` closes to guests (PP-A2, checked from inside by `nitro-pod check`), and PCR3, zero until now, will be the role's hash at the next boot of a sandbox (not looked at; the verifier holds PCR0 and PCR5). How a sandbox's pod is handed credentials is still open (`private-pod-store.md`, Q3).
- **The host is stopped when not in use**; the tap device and network rules don't survive a stop.

The journey: I make an AWS account and one Graviton instance in Seoul that can run sandboxes, by hand, and reach it from this computer.

Done when:

- First, before anything else is set up: Seoul offers a Graviton family on the EC2 guide's list, and a launch with sandboxes enabled is accepted there. Neither doc names regions, and every AWS example is x86.
- An instance of a Graviton family that supports sandboxes runs in Seoul (`ap-northeast-2`), launched with `--enclave-options Enabled=true`, on Amazon Linux 2023 with kernel `6.18.51-120.162` or later.
- The memory pool is reserved (`nitro_enclaves.mempool=` on the kernel's command line; `dmesg` shows the pool) and `/dev/nitro_enclaves` exists.
- Firecracker 1.18 or later for arm64 is installed.
- The parent's slots are counted (`/sys/class/misc/nitro_enclaves/pcie_slots`: 4 to start, each 8 more cost 128 MiB of the pool).
- Written down here: the families Seoul offers, the instance picked and its price, and anything the docs got wrong.
- This computer's new tools (the AWS CLI) are noted in its setup notes.

The guide, from the docs and not yet tried; correct it as it is followed. `R=ap-northeast-2`.

Found so far (2026-11-17): the account and the CLI are set (an IAM user with an access key; `aws-cli-v2` from pacman). Seoul offers M6g, M7g, M8g, C7g, C8g and R8g in `.large` (M9g not at all; C9g in three zones), and `describe-instance-types` says `NitroEnclavesSupport: supported` for m7g and m8g, which has no word on sandboxes: the launch is the test. The pick: **m8g.large** (2 vCPUs, 8 GiB), $0.11034 an hour on demand in Seoul, about $80 a month if never stopped. The SSM name resolves (to an AMI id, on that day).

1. **The account.** A new AWS account, MFA on the root user, a budget alarm (say $30 a month), and an IAM user or SSO login for the CLI; the root user isn't used again. On this computer: the AWS CLI v2, `aws configure sso` or `aws configure`, and `aws sts get-caller-identity` answers.
2. **Is Seoul in?** `aws ec2 describe-instance-type-offerings --region $R --filters 'Name=instance-type,Values=m8g.*,m7g.*,c8g.*,r8g.*' --query 'InstanceTypeOfferings[].InstanceType'` lists what Seoul has. The guide's Graviton list: M6g to M9g, C6g to C9g, R6g to R9g, X2gd, X8g, I4g, I8g, without `.medium` and `.metal`. The real answer is step 4 being accepted.
3. **The pick.** The smallest that leaves room: a `.large` (2 vCPUs, 8 GiB) of the newest M family offered, sandboxes launched with `cpu_overcommit` (without it the parent keeps its first core, and one vCPU is left). On demand, stopped when not in use: a stop ends its sandboxes, and the pool's setting stays. Note the hourly price.
4. **Launch.** A key pair, a security group open to SSH from this computer's address only, then `aws ec2 run-instances --region $R --image-id resolve:ssm:/aws/service/ami-amazon-linux-latest/al2023-ami-kernel-6.18-arm64 --instance-type <pick> --enclave-options Enabled=true --key-name … --security-group-ids …` (the SSM name is Firecracker's docs'; check it resolves). No instance profile: nothing on the host needs AWS credentials yet, and a guest that reached the metadata address would find none.
5. **The kernel and the pool.** `uname -r` is `6.18.51-120.162.amzn2023` or later. `sudo grubby --update-kernel=ALL --args="nitro_enclaves.mempool=4G@0"`, reboot, then `dmesg | grep "nitro_enclaves: CMA pool"` shows the pool and `/dev/nitro_enclaves` exists.
6. **Firecracker.** The aarch64 build of release 1.18 or later from its GitHub releases, checked against the release's sha256; `firecracker --version`.
7. **A first sandbox from the docs' own example**, in direct mode with `debug_mode`, using the parent's own kernel as the guest's (`/boot/vmlinuz-$(uname -r)`, a dracut initrd as in the EC2 guide): its console shows a boot. This proves the host before our image is on it (PP-A2).

### PP-A2 My pod boots as a sandbox

Status: partly done (2026-11-18). Everything is built and measured except the EIF, which waits on AWS: **the published `eif_build` can't make a sandbox's image** (below, and Q6), so there is no PCR0 yet and Firecracker still builds the image itself from the kernel, initrd and command line. The cost of a customer is worked out below, for the developer to read: whether the embedding service stays in every sandbox is theirs to say.

**Tried on the host, 2026-11-18** (image `622f12525329`, confidential mode unless said):

- **The EIF, tried and not had.** `eif_build` 0.3.2, built in a container on the host from AWS's repo (`todayd-eif`; its main branch, commit `9cd7525` of 2026-10-08, a month before sandboxes were announced), has no `--pcie-virtio` in any branch. An EIF it makes from our kernel, initrd and command line (14.7 MB, PCR0 printed) is taken by Firecracker ("Loading pre-built EIF") and then refused at the start: `Failed to start enclave: I/O error (os error 5)`, with CPU overcommit on and off. So the EC2 guide describes a tool that isn't published yet, or not there. Looked for the same day in AWS's image-format repo (pull requests, first page by title; issues; commits), its enclaves CLI (v1.5.3 of 10 Nov is "maintenance") and Firecracker's repo: nothing names sandboxes. The tool printed PCR0 equal to PCR1, so it adds none of the launch's settings. What it means for the plan: nothing for 0.1, whose good hash is pasted in by hand, and PP-A3's verifier is built against PCR0 read from a running sandbox's attestation document (without debug mode), which is what it has to match anyway; for what comes after, `areas/private-pod.md`, "The two links of that trust".
- **A sandbox without debug mode, from an image Firecracker packed itself, reports a real PCR0, the same at every boot** (tried in PP-A3, below). So the verifier doesn't wait for the tool.
- **`nitro-pod` no longer puts `TZ=` on the command line** (PP-A3): a sandbox's pod runs in UTC until its zone reaches it another way.
- **Not seen directly**: Firecracker ending by itself when the pod exits, with the init as it is now (the power-off was shown with a switch on the command line, then made the rule; that image ran `nitro-pod check` to its end). The laptop's microVM wasn't run again after `nitro-pod`, `host-setup.sh` and `rules.nft` changed, and the memory runs used made-up text, not the test journal.
- **A changed block is refused.** One bit flipped in a copy of the disk, three times. In a block of the pod's binary: the disk mounts, `device-mapper: verity: 253:0: data block 144125 is corrupted`, the pod ends with a bus error (signal 7) and the guest stops. In the superblock, and in the first block of the hash tree: `data block 0` / `metadata block 187904 is corrupted`, the mount fails and the guest stops. Nothing of a changed block reaches a process.
- **Memory, with a journal and a device.** The init prints a line every few seconds when the command line has `todayd_memory=<seconds>` (nothing can be run in a sandbox to look). A device paired through the API, a made-up journal put in, its vectors made, then a search by meaning (a script on the host, not in the repo). In MB, of what the guest sees:

  | Sandbox | Journal | Idle, no journal | Least free while embedding | After a search | |
  |---|---|---|---|---|---|
  | 512 MiB (438 seen) | 30 days, 61 KB | 26 free | 18 free | 18 free | holds |
  | 512 MiB | 365 days, 794 KB | 25 free | 4 free | | **the kernel kills the embedding service** after 7 minutes |
  | 768 MiB (688 seen) | 365 days, 794 KB | 205 free | 176 free | 176 free | holds |

  The embedding service is all of it: 380 MB in a 512 MiB sandbox (337 MB of that not backed by its file, so it can't be given back) and 530 to 560 MB when there is room. The pod is 3 MB with no journal and 33 MB with a year of days; the journal and the pod's data in the tmpfs volumes are 13 MB for that year. **768 MiB is the size to plan with**; 512 MiB boots and can't be trusted. A year of days takes 7.4 minutes to embed on the two cores (1.2 s a day), which is what a session would pay at its start if the vectors weren't kept in the store. A search by meaning answers in 0.02 to 0.13 s.
- **Nothing starts the embedding service again** when it is killed: the pod then fails every minute and searches by words only. Not fixed: the cause was too little memory, and a restart would have met the same end. Docker restarted it; whether the init should is open.
- **The metadata address is closed, from inside.** `nitro-pod check` boots the guest into `todayd-pod check-network`: the public internet answers over HTTPS by name, and the host, 169.254.169.254, the host's VPC (172.16/12), 10/8, 192.168/16 and the tailnet are refused. The rules are `pod/aws-nitro/rules.nft`, now with the sandbox's address (192.0.2.0/24) masqueraded; the check no longer looks for "another pod" from a sandbox (it worked the address out from the laptop's numbering and asked a stranger on the internet).
- **The stop.** `SendCtrlAltDel` is refused ("does not supported on aarch64"). Ending Firecracker ends the sandbox: gone 0.13 s after SIGTERM, and after SIGKILL the next one boots as usual; five starts and stops in a row leave the pool as it was. So a stop is a destroy, and nothing in a sandbox is to last: its volumes are memory, and the store (PP-B1) is to confirm a sync only once S3 has the object. That second half is PP-B1's to show. From inside: **when the guest reboots, Firecracker stays, holding the sandbox's memory** (its docs say it exits); when the guest powers off, Firecracker exits with code 0. The init now powers off as a sandbox.
- **`nitro-pod` runs it** (`pod/aws-nitro/host-setup.sh` on the host first: the `todayd-nitro` user, a udev rule giving it `/dev/nitro_enclaves`, the units and the rules): `sudo nitro-pod create test <folder> [--memory 768] [--direct] [--debug]`, then `start`, `stop`, `switch`, `check`, `status`, `logs`, `destroy` as on the laptop. Firecracker runs as `todayd-nitro`, not root. 1.8 to 2.3 s from `nitro-pod start` to `/health` (five starts), 1.6 s in direct mode.
- **Without `--debug` there is no console**: no log, and no first pairing code to read. How the first device pairs with a sandbox is PP-C1's to settle (the attested connection could carry it).
- **One sandbox at a time**: the guest's address is on the measured command line, so every sandbox is 192.0.2.2 and two taps would hold the same network. More than one needs a network namespace each, or the address given another way. Not needed for one user. (A namespace each since 2026-11-26: `beta-many-sandboxes.md`, SLOT-1.)
- **The embedding service runs as a user of its own** (`embed`, uid 1001, added to its folder's `passwd` by `build-image.sh`; the model is its to read).

**What a customer costs, roughly.** A sandbox of 768 MiB takes 802 MiB of the pool (2 MiB, and 16 MiB each for the disk and the network device; Firecracker shows 804). An `m8g.large` has 8 GiB; with about 6.5 GiB given to the pool (4 GiB now) it holds 8 sandboxes at once, and memory is the limit, not the cores or the slots (4 slots now, 12 for 128 MiB more). At $0.11034 an hour that is **$0.014 for a sandbox-hour on a full host**: a customer in session 2 hours a day is about $0.85 a month, 8 hours a day about $3.40, and a host that is half empty doubles it. Without the embedding service a sandbox could be the least there is, 256 MiB (290 with its devices): 22 to a host, $0.005 an hour, so the model in every sandbox costs about three times the memory and under a dollar a month for a light user. It also decides Q2 the same way as before: nothing of the disk is in memory until read.

**With the disk** (2026-11-18, Q2), 2 vCPUs:

| | All in the initrd | Initrd and dm-verity disk |
|---|---|---|
| Initrd | 396 MB | 2 MB (the init, its libraries, 19 drivers) |
| Disk | none | 740 MB (639 MB of files as ext4 with no journal, and the hash tree) |
| `/health`, confidential | 4.6 to 5.3 s | 1.65 to 1.77 s (nine boots) |
| `/health`, direct | 2.0 to 2.1 s | 1.58 to 1.68 s (three boots) |
| Least memory to boot | 2,048 MiB (1,536 fails) | 512 MiB with the model loaded; at 448 and 384 the pod answers and the kernel kills the embedding service for memory |

The guest's kernel reaches the init 0.99 s after it starts, with a 2 MB initrd as with a 396 MB one: that second is the kernel's own, and the rest (the drivers, dm-verity, the mount, the pod listening) is about 0.1 s. The embedding service has its model loaded and listens 0.96 s after it starts, so about 2.7 s after Firecracker does. The init opens the disk itself, by device-mapper's ioctls (no `veritysetup` or `modprobe` in the guest), from `todayd_verity=<data blocks>,<root hash>,<salt>` on the command line, and its lines and the pod's now reach the console.

What was built and found first, with everything in the initrd (2026-11-17):

- **The images are built on the host** (Docker on Amazon Linux, the sources copied by `rsync` over the tailnet): the pod's in 5 minutes the first time on two cores, 5 s after a change; the embedding service's image is multi-arch and builds as it is. `pod/aws-nitro/build-image.sh`, run there, packs both, the drivers and `modprobe` into `~/sandbox/<hash>/initrd.img` beside the host's kernel and the command line, in 12 s.
- **The init** (`pod/aws-nitro/init`) does three things more when the command line asks (`todayd_modules`, `todayd_ip` and `todayd_gw`, `todayd_volumes=memory`): loads the drivers (Amazon's kernel has virtio as modules, so the kernel's own `ip=` can't work), sets `eth0`'s address and route, and makes each volume a tmpfs. A second service named in `/etc/todayd-beside.json` runs beside the pod with a folder as its root: the embedding service, listening inside the guest only. The laptop's microVM is as it was.
- **The size**: 640 MB unpacked (the pod's image 281 MB, the embedding service 359 MB, of which the model 319 MB), 396 MB as a zstd initrd. The embedding image whole is 1.2 GB, and with it the guest couldn't unpack its initrd in 3 GiB ("Initramfs unpacking failed: write error": the root is a tmpfs of half the memory); the script keeps the server, the libraries it loads and the model.
- **The cold boot**, Firecracker's start to `/health` answered, 2 vCPUs and 2,048 MiB: **2.0 s in direct mode, 4.6 s in confidential mode** (one run each). Firecracker's own part is 0.2 to 0.6 s and the guest's kernel reaches the init 1.0 s after it starts in both, 0.8 s of that unpacking the initrd. The difference is before the guest's kernel starts: about 3 s in confidential mode with this image against about 0.15 s with the first test's 21 MB one, so it grows with the image, about 0.7 s per 100 MB. Taken as the image being measured; not confirmed. It bears on Q2: the model on a disk checked by dm-verity would take 319 MB out of what is measured at boot.
- **Memory, first number**: the image boots with 2,048 MiB and not with 1,536, 1,280 or 1,024 (the kernel fails to unpack the initrd and panics). All of it in the initrd costs memory twice while booting (the 396 MB packed and the 640 MB unpacked) and the root tmpfs is held to half the memory. Between 1,536 and 2,048 not tried; what the pod itself uses not measured. Three more boots at 2,048 MiB: 5.3 and 4.6 s confidential, 2.1 s direct.
- **Not seen then**: the init's own lines on the console; the kernel opens `/dev/console` for the init before any `/dev` is mounted, and in an initrd finds none. The init opens it again (2026-11-18).

The journey: I build my pod for arm64 and start it on the host as a sandbox, first in direct mode, where it can still be looked into, then in confidential mode. It answers `/health` from the parent.

Done when:

- The pod, the embedding service and the agent's Python build for arm64 and are covered by what is measured (Q2: a small initrd, and a disk checked by dm-verity whose root hash is on the command line), as an EIF we build ourselves with `eif_build --pcie-virtio`, its flags the same as the launch's (Q6).
- A guest kernel with the confidential-mode drivers boots (Q1).
- `nitro-pod` starts it through the `enclave` key, in direct and in confidential mode; `/health` answers from the parent over plain HTTP.
- The guest has randomness without the virtio entropy device (Q3), and can't reach the parent's metadata address.
- The pod ends cleanly, or a destroy at any moment is shown to lose nothing: `SendCtrlAltDel`, which `nitro-pod stop` uses, is rejected on this backend.
- Measured and written down: the image's size, the time from Firecracker's start to `/health` (a cold boot: it decides whether PP-A4 is needed), and the memory a sandbox needs with the pod idle and after a search by meaning.
- From those, a rough cost of one customer in a session: the sandbox's memory plus 2 MiB and 16 MiB per virtual device, against the instance's price. It decides whether the embedding service stays in every sandbox, and Q2.

### PP-A3 A client checks the sandbox before trusting it

Status: done (2026-11-18), over the tailnet: no public port is open, by choice (below). How it works: `areas/private-pod.md`, "The connection, as built".

**Tried on the host, 2026-11-18:**

- **PCR0 is real and stable.** A confidential sandbox without debug mode, from the image Firecracker packs itself, gives a signed document in 4 to 10 ms (asked from the parent), 4.5 KB. Three boots of image `50c50ac59903`: the same PCR0 (`e85b13e7…`), PCR1, PCR2, PCR5 and PCR6 each time, another sandbox id each time. PCR0 and PCR1 differ, so the launch's settings are in PCR0, as AWS's guide says. PCR3 is zero (the host has no IAM role); PCR4 is the instance. PCR6 is the same from boot to boot, so Firecracker's own EIF carries no build time. Another image (`73d30eb91a38`): another PCR0 (`68cf6f53…`), the same PCR5 (`cec03918…`).
- **In debug mode** PCR0, 1, 2, 5 and 6 read as zero and PCR4 keeps its value; the document is still signed by AWS. The verifier refuses it by name.
- **The certificates**: the root in the document is the one AWS publishes (its zip's hash and the certificate's fingerprint both as on AWS's page), three certificates between it and the signer's, all checked by `rustls-webpki` as they come. The signer's certificate is made about 3 s before the document and lasts 3 hours, so the chain is checked at the document's own time and the document's age against this computer's clock (5 minutes, 1 minute ahead): checked against the clock alone, a client a few seconds behind would refuse every document.
- **The attested connection, from this computer**: `todayd-pod attest https://test.pods.todayd.example --address <the host's tailnet address>:443` shows what the sandbox claims; with `--image` and `--devices` it is trusted, and a wrong image is refused with the PCR0 it has. Through `todayd-route` on the parent, which read the name and passed the bytes on.
- **What the check adds** (five runs, this computer to the host over the tailnet, 6 ms away): connecting and getting the document takes 44 to 52 ms in all; on the open connection `/health` takes 5.1 to 5.7 ms and the document's request 6.2 to 7.3 ms; checking it takes 0.8 to 2.0 ms. So the check costs one round trip, 1 to 2 ms for the hypervisor to sign, and 1 to 2 ms on the client, once per connection to a sandbox.
- **The plain port answers `/health` only** in a sandbox (the API there is 404); the API is on 7532 over the pod's own TLS.
- **The third pre-check, the first pairing with no console, isn't settled**: it is PP-C1's. What PP-A3 shows about it: a sandbox's device list is in memory and gone at each stop, so a code read from a console would be needed at every session; who the owner is has to come with the customer's key over the attested connection instead (`private-pod-sessions.md`).

**Chosen while building; say if any should change:**

- The document carries the SHA-256 of the pod's whole certificate, not of its key alone: the same binding (the handshake proves the key), and nothing to parse on either side.
- TLS 1.3 only, HTTP/1.1 only (the devices' WebSocket is HTTP/1.1's), a P-256 key made at each start of the pod.
- A client trusts one certificate per connection it makes: after a sandbox restarts, its key is new and the client checks again.
- The router takes the pod from the first label of the name (`test.pods.…` is `test`) and listens on 443 on every address of the host. The security group still lets nothing in, so it is reached over the tailnet only, and stays so for 0.1 (the developer, 2026-11-18): the DNS name and the load balancer are put off (`areas/private-pod.md`, Decisions).
- New crates: `ciborium` (CBOR), `rustls-webpki` and `rustls` named directly in the core (both were already there through `reqwest`), `rcgen` and `axum-server` in the pod.

**Not done:** a ClientHello split over several TLS records (the router refuses it; no client seen sends one); the devices' WebSocket through the router (not tried); the apps' own sync client over this connection (PP-C1); the laptop's microVM run again after `nitro-pod` changed.

The journey: from this computer, a small command-line client connects to the pod through the parent, checks the attestation, and only then talks to it.

Done when:

- The pod makes a TLS key at boot and gets an attestation document carrying that key's hash and the client's random value.
- The parent routes the connection by SNI without ending TLS.
- A verifier in the core (Rust) checks the signature chain to AWS's root, the image's hash (PCR0) and the devices present at boot (PCR5) against values given by hand, the random value, and the TLS key; it refuses a sandbox in debug mode, a wrong hash, an old document and a key that doesn't match. Covered by tests with recorded documents.
- Measured: what the check adds to a connection.

### PP-A4 A session gets a sandbox in a second or two

Status: put off (the developer, 2026-11-17), until PP-A2's cold boot says whether it is needed. A waiting sandbox holds its whole memory, and the apps work from their own files, so only a session's first agent reply feels a slow start.

The journey: a signal says a session starts; a sandbox that was already booted is mine, and when I go quiet it is destroyed and another is booted in its place.

Done when:

- A small daemon on the parent keeps a pool of two or three booted sandboxes, gives one out on a signal, destroys it after an idle time, and refills the pool.
- Measured: signal to first API call answered, against 1 to 2 seconds; what a standby costs in memory.

### PP-A5 A smaller embedding model in the sandbox

Status: looked into 2026-11-19, and nothing to build unless the developer says otherwise: no smaller model is as good, and 4 bits saves no memory (below). First asked for by the developer, 2026-11-19, as part of 0.1 and before the week of PP-C2.

The journey: my pod's sandbox carries a smaller model for search by meaning. A session leaves more memory free, and my searches find what they found before.

Done when:

- The sandbox's image has the smaller model in place of EmbeddingGemma-300M at 8 bits (319 MB in memory), such as the same at 4 bits (about 180 MB; `private-pod-sessions.md`, Q4). The image is built again, and its new PCR0 is in `private-pod.json`.
- The journal on the private pod is embedded again once, as a new profile.
- Measured again, as in PP-A2 and PP-C0: memory with the model loaded and with three years of text, and whether a sandbox still needs 768 MiB.
- The search's quality is compared with the model as it is, on the same journal and the same searches.

To settle in the story (as it stood before the look below, which answers the first two; the third falls away with no new model):

- Which model: the 4-bit file hasn't been downloaded, and nothing else has been looked at.
- How quality is judged: there is no benchmark for search by meaning yet (the research benchmark measures something else).
- Whether today's pod takes the model too, or the two pods carry different profiles.

**Looked into on 2026-11-19, on this laptop; nothing changed. The finding: EmbeddingGemma-300M at 8 bits stays the best choice, on memory too, and it needs less than was thought.** `llama-server` from the pod's embed image (llama.cpp b12063) on 2 cores, each model embedding My Journal (408 chunks of my own entries, 219 of notes) and 15 searches (step 1's of `epics/done/search-by-meaning.md` and a few more, one of them nonsense); the server's memory read after the embedding (`VmRSS`).

| Model | File | Server's memory | The 8-bit model's first day, found first / in the top 5 |
|---|---|---|---|
| EmbeddingGemma-300M, 8 bits (today's) | 334 MB | 457 MB | 15 / 15 |
| The same at 4 bits, made here with `llama-quantize` (Q4_K_M, the token table too) | 187 MB | 464 MB | 14 / 14 (the one off is the nonsense search) |
| The same, the token table kept at 8 bits | 288 MB | 456 MB | 14 / 14 |
| The same, Google's QAT at 4 bits (`ggml-org/…-qat-q4_0-GGUF`) | 278 MB | 462 MB | 10 / 15 |
| The same, Q4_K_M (`mradermacher`) | 236 MB | 407 MB | 9 / 14 |
| EmbeddingGemma 2 (Google, 2026-11, Apache; text part 270M) | 310 MB | 573 MB | 7 / 13 |
| Granite 97M multilingual r2 (IBM, 2026-04, Apache, 384 dimensions) | 115 MB | 274 MB | 8 / 14 |
| Granite 107M multilingual (512 tokens, chunks of 450 characters) | 121 MB | 284 MB | 7 / 11 |
| multilingual-e5-small (512 tokens) | 131 MB | 215 MB | 0 / 1 |

- **A 4-bit file of our own searches like the 8-bit one** (the same text's vectors: cosine 0.98; the same scores, so the same cutoff) **and saves no memory**: llama.cpp unpacks 4-bit weights into private memory when it loads them (273 MB private against 119 MB), where the 8-bit file is used as it lies on the disk, and of its token table (262,144 rows, 200 MB) only the rows of tokens met are ever read.
- **Held to a limit** (the model's file counted in it, 279 chunks): at 8 bits the server ran at 330 MB as with no limit, at 270 MB 8% slower, at 220 MB 14% slower with a query at 69 ms for 27; at 4 bits it ran at 330 MB and was killed for memory at 270 and at 220. So the 457 MB is mostly the file's pages, which the kernel can take back, and **the server's real need at 8 bits is about 270 MB**.
- **The published 4-bit files aren't the same model**: both lack the two dense layers at the model's end (`dense_2`, `dense_3`), so their vectors are unrelated to today's and a nonsense search scores like a match (0.35 and 0.53, for 0.24).
- **EmbeddingGemma 2** takes more memory and is a third slower, its scores bunch (matches 0.72 to 0.80, nonsense 0.69), and its own card gives it the same multilingual MTEB score as the 300M (61.36 and 61.15).
- **The smaller models** take 170 to 240 MB less by `VmRSS` (not tried under a limit), and this llama.cpp doesn't run them usably: e5-small's results are noise (every score 0.91 to 1.00), and Granite's don't part a match from noise (r2: firsts 0.80 to 0.88, nonsense 0.82). Whether that is the models or this runtime wasn't checked against their own code. Not run: Harrier 270M (291 MB), Jina v5 nano (232 MB, non-commercial licence).
- **Published, for Korean**: on the ko-embedding-leaderboard (seven Korean retrieval sets) EmbeddingGemma-300M has 78.19 for bge-m3's 79.30, at half its size; none of the smaller models is listed there.
- The scripts and the model files are not kept. The check's way: each model's server in Docker on two cores (`--cpuset-cpus 0,1`), the day files split at entries without the agent's replies; the limit by `docker run --memory`, with the model copied into the container so its pages count.
- **What follows**: nothing to change in the image. The sandbox's "about 140 MB left of 768 MiB" (PP-C0) should be read again knowing that most of the embedding server's memory can be taken back: to measure in a sandbox what is left when something asks for it (the agent's Python, a large attachment), before deciding between 768 MiB and 1 GiB.

## Open questions

### Q1 The guest kernel for confidential mode

Firecracker's docs say confidential mode needs guest virtio drivers with a proposed extension (`VIRTIO_F_DMB`) that isn't in mainline Linux, and an EFI kernel (`CONFIG_EFI_STUB`, the default on arm64), with `CONFIG_NSM` for attestation. Mostly answered by a second reading (2026-11-17): Amazon Linux 2023's `kernel6.18` from `6.18.51-120.162` works as a guest kernel with the patches in it, and Firecracker's current CI guest kernels carry them too (the patches are in its `resources/patches/dmb/`), on arm64 as well. So no kernel of our own: a published one, pinned by its hash. Tried 2026-11-17 (PP-A1): the parent's own kernel (`6.18.62-127.179.amzn2023`) boots as a confidential guest on arm64 and has the `nsm` module. Answered; Firecracker's CI kernel is not needed.

### Q2 The initrd, or a disk checked by dm-verity

Only the kernel, initrd and command line are measured. The pod's root filesystem was 331 MB in HOST-1 (mostly Debian, git and tools), and since then the pod runs beside an embedding service (`llama-server` with EmbeddingGemma-300m) and the agent runs Python. All of it in the initrd means a large image held in memory, more memory per sandbox and slower standby boots. The other way: the bulky, unchanging parts on a read-only disk checked by dm-verity, its root hash on the measured command line.

**Decided 2026-11-18 (the developer): the disk checked by dm-verity is the default**, from PP-A2's first numbers (4.6 s to boot against 2.0 s in direct mode; 2,048 MiB needed to boot 640 MB of files); why is in `areas/private-pod.md`, Decisions. To build in PP-A2: what stays in the initrd (the init, `modprobe` and the drivers, with `dm_verity` and `virtio_blk` among them, and whatever opens the disk), the disk's image and hash tree made by `build-image.sh`, the root hash on the command line, and the same measurements again.

### Q3 Randomness in the guest

The virtio entropy device is rejected in confidential mode. Answered 2026-11-17 (PP-A1): a confidential guest on Graviton4 has both the CPU's generator (`rng` in `/proc/cpuinfo`) and the attestation device as a hardware source (`nsm-hwrng`), and the kernel reports its generator seeded at boot. The TLS key (PP-A3) is made from `getrandom`, which waits for the kernel's generator, seeded at 0.0 s here.

### Q4 What isn't known about arm64

Firecracker's docs say the backend supports x86_64 and arm64 and give no list of what differs on arm64. One search result claimed sandboxes need 8th-generation Intel instances, against the EC2 guide; taken as a mix-up with nested virtualization, to be settled by PP-A1.

### Q6 The expected hash

Answered by a second reading (2026-11-17), not tried: `eif_build --kernel … --cmdline … --ramdisk … --pcie-virtio --output …` prints PCR0, which covers the kernel, command line and initrds, then the image's feature flags (CPU overcommit, hotplug), and so differs from what `nitro-cli` reports for the same files. Firecracker doesn't report the measurements of an EIF it builds itself, so we build the EIF and give it to Firecracker, with the launch's settings the same as the build's (or the launch fails). PCR5 covers the devices present at boot and is read from a running sandbox; PCR3 and PCR4 are the parent's role and instance id, and are no proof of the image: they keep their values in debug mode. Tried 2026-11-18 (PP-A2): the `eif_build` that is published has no `--pcie-virtio`, and its EIF doesn't start as a sandbox.

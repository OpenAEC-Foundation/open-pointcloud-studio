# Ecosystem readiness

This is the record of issue [#33](https://github.com/OpenAEC-Foundation/open-pointcloud-studio/issues/33): what Open Pointcloud Studio delivers for each system, the library and the service it offers besides the desktop application, how its MCP servers, its interface, its signatures and its cloud deployment stand, and for each requirement of the issue which check proves it and what is still open.

## Published SDK compatibility, checked 23 December 2026

A C11 client built against v2026.48.0 ran unchanged with the v2026.52.0 library on all five SDK targets. The macOS 26 arm64 runner compiled the client once and verified its SHA-256 after each library swap. Both versions reported ABI 1.0, read 1,000 points and read back all 500 points exported to LAZ. With the new library, callback cancellation, retry, thread-local errors and export-limit rollback also passed. [Apple silicon test log](https://github.com/OpenAEC-Foundation/open-pointcloud-studio/actions/runs/51257085954/job/158330027443) · [Windows x64, Linux amd64 and arm64, and macOS Intel jobs](https://github.com/boazeggs/open-pointcloud-studio/actions/runs/50898695289)

## Published evidence, checked 21 December 2026

The latest verified stable release on 21 December was **v2026.52.0**. Its release runners downloaded the published files and verified Windows Authenticode signatures, macOS notarization on Intel and Apple silicon, and OpenPGP signatures on the Linux checksum manifest and both AppImages. The Linux runner also verified the published API image attestation. [Release](https://github.com/OpenAEC-Foundation/open-pointcloud-studio/releases/tag/v2026.52.0) · [Verification report](https://github.com/OpenAEC-Foundation/open-pointcloud-studio/releases/download/v2026.52.0/open-pointcloud-studio_2026.52.0_verification.md)

On Windows 11 Enterprise ARM64 (build 26200), Edge downloaded the signed x64 installer with its internet-zone marker. UI Automation completed all five installer pages. The installed v2026.52.0 viewer loaded the 112,586-point PCL room scan. Hiding the scan changed 17,816 pixels of the 960 × 694 viewport. This run used x64 emulation on a hosted VM with development tools. The manual first install on clean x64 Windows remains open. [Windows test log](https://github.com/boazeggs/open-pointcloud-studio/actions/runs/50909759410/job/157151114677) · [Wizard and viewer screenshots](https://github.com/boazeggs/open-pointcloud-studio/actions/runs/50909759410/artifacts/17485195978)

On Linux amd64, the C11 example compiled against the published 2026.48.0 SDK ran unchanged with the 2026.52.0 library. Both libraries reported ABI 1.0, read the 1,000-point XYZ fixture, enforced the export limit and read all 500 exported LAZ points through the index. An independent laspy comparison found identical point records and coordinates in both output files.

The compatibility workflow compiles the older SDK client once on each runner, swaps the shared library, checks the executable hash and verifies the reported library version. It also checks callback cancellation, retry, thread-local errors and export-limit rollback against the new library. [Platform results](https://github.com/boazeggs/open-pointcloud-studio/actions/runs/50898695289) · [Test script](https://github.com/boazeggs/open-pointcloud-studio/blob/5f997bc39ba55c647ab05bf69a9cf91eb4b96808/scripts/check-published-sdk-client.py)

The published Mac SDK archives contain byte-identical copies of the public C header and `examples/inspect.c`. Inspection of the arm64 slices with LLVM showed the same 15 exported C function names, install name (`@rpath/libops_pointcloud.dylib`) and minimum macOS version (11.0). In the v2026.52.0 release check on Apple silicon, the example built with the new SDK read 1,000 points, exported 500 and read all 500 through the index. [Published arm64 verification](https://github.com/OpenAEC-Foundation/open-pointcloud-studio/actions/runs/50775029996/job/156714640289)

## Published SDK compatibility, checked 26 November 2026

A C11 program built with the published 2026.45.1 SDK ran unchanged with the 2026.48.0 library on Windows x64, macOS Intel and Apple silicon, and Linux amd64 and arm64. Each native runner verified both archive checksums, compiled the older SDK’s `examples/inspect.c` once and ran it with each release’s shared library. The program reported the loaded release version and ABI 1.0 in each run. Its executable SHA-256 stayed the same across the library swap.

On both releases the program read 1,000 points, received `OPS_ERROR_LIMIT` for an oversized export, exported 500 points to LAZ and read all 500 back through the index. The [five-platform run](https://github.com/boazeggs/open-pointcloud-studio/actions/runs/45753235614) records the archive and executable hashes. The [test script](https://github.com/boazeggs/open-pointcloud-studio/blob/0d22a882856cf7bde9793095d530d18c1397ec20/scripts/check-published-sdk-client.py) includes the compiler commands and the runtime library names for each platform.

## Published evidence, checked 25 November 2026

The release runners verified the downloaded Windows, macOS and Linux packages and SDK libraries. The Windows Authenticode checks passed for publisher Impertio Studio B.V. The macOS checks passed on Intel and Apple silicon for Developer ID team `7KFV4QY98M`. The Linux runner verified the OpenPGP signatures on the checksum manifest and both AppImages. It also pulled the attested API image with digest `sha256:ee66ea26689a1f71eeb891be00661f97fa3d7dcdc8f08d5087cdb7d8082f089d`. See the [published verification record](https://github.com/OpenAEC-Foundation/open-pointcloud-studio/releases/download/v2026.48.0/open-pointcloud-studio_2026.48.0_verification.md) and [release run](https://github.com/OpenAEC-Foundation/open-pointcloud-studio/actions/runs/45540574535).

A separate Linux amd64 check compiled the C11 example against the published SDK header and shared library outside the repository. It read 1,000 fixture points, checked that an export over its configured limit returned `OPS_ERROR_LIMIT`, exported 500 points and read all 500 back through the index. To reproduce this from the extracted [SDK archive](https://github.com/OpenAEC-Foundation/open-pointcloud-studio/releases/download/v2026.48.0/open-pointcloud-studio-sdk_2026.48.0_linux-amd64-so.tar.gz), run:

```sh
cc -std=c11 -Wall -Wextra -Werror -Iinclude examples/inspect.c -Llib -lops_pointcloud -o inspect
mkdir -p sample-output
LD_LIBRARY_PATH="$PWD/lib" ./inspect sample-output
```

The OpenAEC Installer update manifest includes minisign signatures for the Windows x64 installer and both Linux AppImages. The [command-line client check](#ai-assistant-clients) covers discovery, reading, thinning and undo. On 25 November the desktop-client check, interactive confirmation, AWS deployment smoke test and full UI component parity were still open under [#33](https://github.com/OpenAEC-Foundation/open-pointcloud-studio/issues/33). See the [versioned update manifest](https://github.com/OpenAEC-Foundation/open-pointcloud-studio/releases/download/v2026.48.0/latest.json).

## Published evidence, checked 5 November 2026

The [published verification record](https://github.com/OpenAEC-Foundation/open-pointcloud-studio/releases/download/v2026.45.1/open-pointcloud-studio_2026.45.1_verification.md) reports success for the [release run](https://github.com/OpenAEC-Foundation/open-pointcloud-studio/actions/runs/41555995130) and [replacement Intel Mac check](https://github.com/OpenAEC-Foundation/open-pointcloud-studio/actions/runs/41567418555). Its downloaded SHA-256 sidecar verified locally on 5 November. The checks below were performed by those platform runners, rather than repeated on this Linux workstation.

| Area | Versioned evidence | Remaining limit |
| --- | --- | --- |
| Windows x64 application, installer and SDK DLL | Valid Authenticode and timestamp; publisher Impertio Studio B.V.; clean Windows Server container ran version/export | Interactive installation on Windows 10/11 is a separate check |
| macOS universal application, DMG and SDK dylib | Developer ID Maarten Vroegindeweij, team 7KFV4QY98M; Gatekeeper/notarization/ticket checks on arm64 and Intel | Original Intel runner had an Apple network failure; replacement is linked above |
| Linux amd64/arm64 packages and SDK | Checksums and GitHub build attestations; OpenPGP manifest and both AppImages verified against fingerprint `13F6D414ADEE4ED4CD09AC60601D86C93C504D29` | OpenPGP covers the other packages through the signed manifest |
| Linux runtime | Ubuntu 24.04 `.deb` installation and Ubuntu 22.04 extracted AppImage start | These are clean containers, not every desktop distribution |
| Headless API image | Published digest `sha256:417e869953dac1584dbf185149cc15e69a1664326aa9a44f00e05c8108120a14`; attestation, pull and version passed | A local/container test does not establish deployment in AWS |
| Claude clients, UI parity and AWS | Existing setup/contracts remain below | On 5 November the Claude Desktop/Code checks, full component parity and deployed AWS smoke test were still open |

Publication now requires all five platform signing proofs; draft-only warnings are not permission to publish. At the time of this check, updater minisign integration was tracked separately in #40.

## Contents

- [How to read it](#how-to-read-it)
- [Capability matrix](#capability-matrix)
- [Clean machines](#clean-machines)
- [Library boundary](#library-boundary)
- [Cloud API](#cloud-api)
- [MCP verification record](#mcp-verification-record)
- [AI assistant clients](#ai-assistant-clients)
- [UI and the OpenAEC Style Repo](#ui-and-the-openaec-style-repo)
- [Signing per file](#signing-per-file)
- [Deployment on AWS](#deployment-on-aws)
- [The requirements of issue #33](#the-requirements-of-issue-33)
- [Open items and deferred work](#open-items-and-deferred-work)

## How to read it

Every piece of evidence below is one of these kinds:

- **Local**: a check that ran on a development machine (Windows 11, Rust 1.99.0 with the GNU target) on 25 October 2026. Unless a line says otherwise, it ran on commit `386c863`, which joins the shared operations, the cloud API, the C library, the container, the deployment definition and the release wiring. The branch that carries this document adds to it the generated demo scenes (an example of the core, with a dependency for its tests only), the pictures taken from them, and more attempts for the notary steps of the macOS packages; the sources of the core, the desktop application, the service and the library, `deploy/` and the CI, SDK, Container and Release workflows are those of `386c863`.
- **Local, on this branch**: with this document, on 25 October 2026, `cargo test --workspace --locked` passed (core 555 with 3 ignored, core `disk_caches` 1, the demo scenes 3, desktop 722 with 9 ignored, ui 21, server 42, sdk `abi` 19 and `caches` 1), `bash native/packaging/test-scripts.sh` gave 86 ok, and `release-notes.sh --check 2026.43.0` and `set-version.sh check` passed.
- **CI**: a workflow and its job, and the step where it matters. In the historical 25 October audit these lines describe intended checks; the published evidence above records the subsequently completed release checks.
- **Owner**: what waits for a decision, an account or a hand of the owner of the project.

The evidence of record comes from the published tag run of a release: its jobs, its `verify-release` job and the verification record `open-pointcloud-studio_VERSION_verification.md` it attaches to the release. A draft run (*Leave the release as a draft*) is a dry run: it pushes no image and publishes nothing, so it proves the build and the checks, not the published files. A requirement of the issue is ticked only when its evidence is in, and this document then names the release, the run and the date.

## Capability matrix

This matrix records the platforms and component revisions verified for 2026.48.0 in November. As of 27 November 2026, GitHub listed 19 published releases and marked none as a prerelease. The experimental ARM64 desktop and preview cloud API ship under the stable tag. Historical introduction versions are retained where established; “by 2026.45.1” identifies the verified delivery without claiming its earliest release. Release numbers follow [Releasing](../native/packaging/README.md#releasing).

| Delivered as | System or runtime | Processors | Status | Version | Since | Evidence |
| --- | --- | --- | --- | --- | --- | --- |
| Installer `_x64-setup.exe` and zip `_windows-x64.zip` | Windows 10 and 11 | x64 | stable | 2026.48.0 published | installer 0.6.0, these names 0.8.0 | Packages `windows`; Release `verify-release` (windows) |
| Disk image `.dmg` and archive `_macos-universal.tar.gz` | macOS 11 and later | arm64 and x86-64 in one file | stable | as above | 0.8.0 | Packages `macos`, `verify-macos`; Release `verify-release` (macos-arm64, macos-x86_64) |
| `.deb`, AppImage and `_linux-amd64.tar.gz` | Linux with a C library of version 2.35 or newer, the C++ runtime of GCC 12 or newer, X11 or Wayland | amd64 | stable | as above | 0.8.0 | Packages `verify-linux`; Release `verify-release` (linux) |
| `_arm64.deb`, `_arm64.AppImage` and `_linux-arm64.tar.gz` | as above | arm64 | experimental: built and tested on build machines with software rendering only | as above | 0.8.0 | Packages `verify-linux` (arm64) |
| Command-line modes (`--export`, `--section`, `--drawing` and the others) | in every desktop package, without a window | as the package | stable | as above | 0.4.0 | `cli_help.rs`; `smoke-test.sh` in the Packages workflow |
| Local command API | a running window, on 127.0.0.1 with a token; `native-rust-v1` | as the package | stable; changes are additive, and a release that adds a command or a field raises the revision | revision 18 in 2026.48.0 | 0.4.0 | `native_api.rs` and `mcp/tests.rs` hold [API.md](../native/API.md) to the code |
| MCP over standard input and output (`--mcp`) | in every desktop package | as the package | stable | as above | 0.7.0 | Packages `verify-linux`, step *External MCP client* |
| Managed desktop with MCP over Streamable HTTP (`--mcp-http`) | Linux with a running Studio window | amd64, arm64 | tested on the released native packages | 2026.48.0 published | by 2026.48.0 | Both AppImages opened a 12-million-point scan and reopened its edited layer. [Package test](https://github.com/boazeggs/open-pointcloud-studio/actions/runs/45965230726) |
| C library `ops_pointcloud`, ABI 1.0: `ops_pointcloud.dll` | Windows 10 and 11 | x64 | new; ABI 1.x is stable | 2026.48.0 published | by 2026.45.1 | SDK `windows` |
| `libops_pointcloud.dylib` | macOS 11 and later | arm64 and x86-64 in one file | new | as above | as above | SDK `macos`, `macos-x86_64`; Release `verify-release` (macos-arm64, macos-x86_64) |
| `libops_pointcloud.so.1` | Linux with a C library of version 2.35 or newer | amd64, arm64 | new | as above | as above | SDK `linux` |
| Rust crate `pointcloud-core`, entry point `pointcloud_core::ops` | by the git tag `vYYYY.W.N`; tested on Linux, Windows and macOS | any the core builds for | new; no semantic versioning beyond the one-release notice of [Compatibility](library.md#compatibility) | as above | as above | CI `native`; SDK `linux` (amd64), step *Build and run the Rust consumer* |
| Container image of the cloud API, `ghcr.io/openaec-foundation/open-pointcloud-studio-api` | Linux containers | amd64 | preview, until it has passed its smoke test in the cloud deployment | as above | as above | Container `image`; Release `image`, `verify-release` (linux) |
| MCP over Streamable HTTP (`POST /mcp` of the cloud API) | in the image | amd64 | preview, with the image | as above | as above | Container `image`, step *External MCP client* |

The 27 November binary inspection covered the Studio and CAD executables and the C SDK in the published archives. The Windows files contain AMD64 PE headers. On macOS, each file contains Intel and Apple silicon slices with a deployment target of 11.0. On Linux, the x86-64 and AArch64 binaries each require glibc symbols through GLIBC_2.35. The release job pulled the API image by digest. An anonymous GHCR pull-token request returned HTTP 401 on 27 November. The AWS template accepts a registry secret through `RegistryCredentialsSecretArn`. [Versioned evidence](https://github.com/OpenAEC-Foundation/open-pointcloud-studio/issues/33#issuecomment-7217084160) · [AWS parameters](../deploy/aws/README.md#parameters)

What is not delivered or does not apply, and why:

| Requirement | Here | Why |
| --- | --- | --- |
| .NET assembly | not delivered | The C library can be called from .NET through P/Invoke; a wrapper of its own is deferred |
| WebAssembly or a browser edition | not delivered | A desktop tool with a GPU view of scans of many gigabytes on local disks. The frozen `classic/` prototype is no supported edition |
| Android or iOS | not delivered | The same reason |
| Web view runtime | not applicable | The window is drawn by the application itself and uses no web view, so no web view runtime is installed or carried |
| Native in-app updater | not delivered | Native releases are downloaded from the release page. The separate OpenAEC Installer consumes the published [signed package entries](https://github.com/OpenAEC-Foundation/open-pointcloud-studio/releases/download/v2026.48.0/latest.json) |
| Image for arm64 | not delivered | Deferred; the image and the prepared deployment are for Linux on x86-64 |
| Installable MCP bundle | not delivered | Deferred; a client starts the desktop server from its configuration ([Starting it from a client](../native/MCP.md#starting-it-from-a-client)) |
| Interactive MCP app or connector | not delivered | Tracked under [style book #9](https://github.com/OpenAEC-Foundation/OpenAEC-style-book/issues/9) |

## Clean machines

The following table preserves the 25 October 2026 test plan and results known at that time. Its “not run yet” entries are historical. The latest platform checks are recorded under [Published evidence for 2026.52.0](#published-evidence-checked-21-december-2026).

| Job | Machine | What it does | Result |
| --- | --- | --- | --- |
| Packages `windows` | windows-latest build machine | installs the setup silently, smoke-tests the installed application and uninstalls it silently; *Check the runtime dependencies* fails on a DLL that a clean Windows lacks | not run yet |
| Packages `verify-linux` | ubuntu-24.04 (amd64), ubuntu-24.04-arm (arm64) | installs the `.deb`, starts the window under a virtual display, starts the AppImage mounted and unpacked and the archive binary | not run yet |
| Packages `verify-macos` | macos-15-intel (x86-64), macos-26 (arm64) | mounts the disk image, checks the notarization when the files are signed, installs by copying and starts the window on arm64 | not run yet |
| Release `verify-release` (windows) | windows-2025 | runs the published zip in a Windows Server container (ltsc2025) with nothing installed: `--version` and `--export` of a small file | 2026.44.0: the four Windows files signed and timestamped, no C runtime needed; the container check ran in Server Core, where the program cannot start (it lacks `d3dcompiler_47.dll`, which every Windows 10 and 11 has); from the next release on it runs in the full Server image |
| Release `verify-release` (linux) | ubuntu-24.04 | installs the published `.deb` with `apt-get` in a clean `ubuntu:24.04` container and starts the published AppImage with `--appimage-extract-and-run --version` in a clean `ubuntu:22.04` container | not run yet |
| Release `verify-release` (macos-arm64, macos-x86_64) | macos-15, macos-15-intel | marks the published disk image as downloaded and assesses it as the system assesses a download | 2026.44.0: the app accepted as "Notarized Developer ID" on both machines and the image's stapled ticket valid; the image itself had no signature of its own, so `spctl -t open` rejected it; from the next release on the image is signed before it is notarized |

What these checks do not show: the build machines have compilers and runtimes installed, so their install tests show that a package installs and starts, not that a clean system has all it needs; the containers are clean but have no display, so they start the application without a window. Server Core lacks graphics libraries that the application loads at start, so the check uses the full Windows Server image; it runs after the release is public, so a failure does not hold the release back: it shows in the verification record and fails the run. A Windows machine without a container engine records that instead of failing.

So each system also gets one check by hand, with a release as a user downloads it. On Windows that is Windows Sandbox or a clean virtual machine; Windows Sandbox is a system setting (Windows Features, *Windows Sandbox*, then a restart), which the owner switches on. On macOS and Linux it is a clean virtual machine, or the record that none was available.

```text
System and build:
Installed before:     nothing
Release and file:     open-pointcloud-studio_VERSION_...
Downloaded with:      the browser, so that the system treats it as a download
Warnings shown:
First start:
Sample scan opened:   (a public data set of native/TEST_DATA.md)
Result:
Date:
```

Later automated checks opened the 112,586-point PCL room scan with v2026.48.0 after a browser download on Windows 11 ARM64 (x64 emulation) and macOS, and after installing the DEB in Ubuntu 22.04 containers on amd64 and arm64. Manual first-install checks on clean end-user desktops remain open. [Windows 11 with Edge](https://github.com/OpenAEC-Foundation/open-pointcloud-studio/issues/33#issuecomment-7260725272) · [macOS with Safari](https://github.com/OpenAEC-Foundation/open-pointcloud-studio/issues/33#issuecomment-7259082790) · [Ubuntu 22.04](https://github.com/OpenAEC-Foundation/open-pointcloud-studio/issues/33#issuecomment-7220877828)

## Library boundary

The point-cloud core, `pointcloud-core` in `native/core`, is licensed LGPL-3.0-or-later. Its supported entry point for other programs is `pointcloud_core::ops` and the types it names: one function for each whole operation (open, inspect, convert or crop, section drawing, terrain and surface mesh, index), each long one with a check that can stop it. The command line, the cloud API and the C library call these functions and calculate nothing of their own. A program that does not fetch 3D BAG buildings turns the default feature `bag3d` off and builds without network code. The core is used by the git tag of a release; a change that breaks `ops` or the C interface is announced in CHANGELOG.md under a "Library" heading one release ahead.

[docs/library.md](library.md) has the [boundary](library.md#boundary), the [compatibility rule](library.md#compatibility), the [errors](library.md#errors-in-rust), the duties of the [licence](library.md#licence), the [Rust consumer](library.md#the-rust-consumer) and the [C library](library.md#c-library).

The C library `ops_pointcloud` has 15 functions declared in the hand-written header `ops_pointcloud.h`, ABI 1.0: status codes 0 to 7 with a message per thread (`ops_last_error`), structs that grow at the end by their `struct_size`, strings freed with `ops_string_free`, callbacks on the calling thread, a library that is never unloaded, and no disk caches unless the program asks. The DLL has the static C runtime and loads only libraries of the system; the Linux library has the soname `libops_pointcloud.so.1`; the macOS library is universal with the install name `@rpath/libops_pointcloud.dylib` and runs from macOS 11.

Evidence:

- Local: `cargo test --workspace --locked` passed: core 555 tests (3 ignored), among them the tests of `ops` against the calls the command line made before; core `disk_caches` 1; desktop 722 (9 ignored), among them `cloud_parity.rs`, which holds the command line, the drawing job of the window and the cloud API to `ops`; sdk `abi` 19, which holds the header to the library, and sdk `caches` 1.
- Local: `check-exports.sh` on the DLL built with the GNU target: "15 functions, as the header declares". `examples/inspect.c` built with `gcc` 15.2 (MinGW-w64) and `-std=c11 -Wall -Wextra -Wpedantic -Werror` gave no warning, and ran with exit code 0: `ops_pointcloud 2026.43.0, ABI 1.0: 1000 points read, 500 exported, 500 read through an index of 1 nodes`. The header passed `clang` 19 with `-Wconversion -Wsign-conversion -Werror`, and as C++17. `native/sdk/packaging/test-sdk-packaging.sh`: 32 ok.
- Local, earlier on 25 October 2026 in the review of the library, on the same library source: the DLL for the `x86_64-pc-windows-msvc` target with the static runtime, the example built with `cl /W4 /WX` and run against a locally packed archive, and the Rust consumer built without `--locked` and run.
- CI: CI `native`, steps *Test Rust workspace* (Linux, Windows, macOS) and *Check the core without default features* (Linux). SDK `linux` (amd64 and arm64): the soname, the exports, the C library baseline, the archive, and the example against the unpacked archive and linked statically; on amd64 also *Test the SDK packaging scripts* and *Build and run the Rust consumer*, and on `main` *Build the Rust consumer from the repository by its git address*. SDK `windows`: the static runtime, *Check the runtime dependencies*, the exports, the version details, the example with `cl.exe`, *Sign the DLL* and *Report the signatures*. SDK `macos` and `macos-x86_64`: universal, the oldest macOS, *Sign and notarize the library*, the exports, the example on both processor types. Release `verify-release`: the example against the published macOS archive on both processor types, and the attestations of the published Linux archives.
- The [Windows SDK job for 2026.48.0](https://github.com/OpenAEC-Foundation/open-pointcloud-studio/actions/runs/45540574535/job/138957917529) ran `dumpbin /dependents` on the x64 DLL. It reported the four system dependencies listed in the [Windows library documentation](library.md#windows).

## Cloud API

`open-pointcloud-studio-api` takes a point-cloud file in the request and runs one of five read-only tools on it: `inspect`, `convert` (also only the points in a box, turned or not), `section_drawing` (DXF or DWG), `terrain_mesh` and `surface_mesh` (OBJ). REST and MCP answer on one port, the OpenAPI 3.1 document is at `/v1/openapi.json`, the keys are bearer keys checked against their SHA-256, and every answer that is not a success is the JSON of `error_code`, `melding` and `remedie`. Nothing is kept between calls.

[docs/cloud-api.md](cloud-api.md) has the [endpoints](cloud-api.md#endpoints), the [errors](cloud-api.md#errors), the [keys](cloud-api.md#keys), the [limits](cloud-api.md#limits), [what is not in the cloud](cloud-api.md#what-is-not-in-the-cloud) and the [extensions to the shared contract](cloud-api.md#extensions-to-the-shared-contract). A test of the server holds its list of tools and its table of errors to the code.

The smoke test runs against any address of the service:

```bash
bash deploy/cloud-api/smoke.sh BASE_URL KEY --version VERSION [--limit-mib N] [--load]
```

Evidence:

- Local: the server tests, 42 passed.
- Local: the image built from `deploy/cloud-api/Dockerfile` with version 2026.43.0 and revision `386c863`. `check-image.py config` gave 17 ok: user `10001:10001`, the health check, the entry point, `/work` as a volume, the environment, no `OPENAEC_API_TOEGANG`, and the labels with that version and revision. The service refused to start in four cases, each with exit code 2 and the variable named: no keys, open access together with keys, and open access in a managed container runtime, once for each of two of the variables by which the service recognises one ([Keys](cloud-api.md#keys)).
- Local: the container ran with a read-only root, `/work` as its only writable folder, user 10001, 4 GiB of memory, a random key and a body limit of 8 MiB. It was healthy after 3 s and logged a worst case of 3194 MiB. `smoke.sh` as the Container workflow runs it passed 22 of 22 checks; with `--load` (two section drawings at once, then health) 24 of 24. With a wrong key and a wrong version it failed as it should, with 7 of 21 checks passed. Afterwards `/work` held only the empty `tmp`, the process ran as `uid=10001`, and the log, with 85 requests of one JSON object each, held neither the key, nor the whole hash of the key, nor base64 of the test files. The notices in the image are those of the service's crates: they name `acadrust`, under the MPL-2.0, and otherwise permissive licences only, and they do not name `reqwest`, the HTTP client of the 3D BAG feature, which the service leaves out.
- CI: Container `image`: the build, the checks of the image and of the refusals, *Smoke-test the container*, *External MCP client*, the empty work folder, the log and the notices; with a version, the artifact `api-image`. Release `image` pushes it by its digest and attests it in a tag run only; `publish` gives it the version as its tag after the release is public; `verify-release` (linux) pulls it by version, compares the digest, verifies the attestation and runs `--version`.
- Owner: confirm English `melding` and `remedie` beside the shared Dutch codes, and give the go to propose the extensions on [style book #12](https://github.com/OpenAEC-Foundation/OpenAEC-style-book/issues/12).

## MCP verification record

`native/packaging/mcp-client-check.py` checks an MCP server from the outside with the reference Python SDK of the protocol (the package `mcp`), pinned with hashes in `mcp-client-requirements.txt`. It writes a record in Markdown, which CI adds to the summary of its job.

### The desktop server, over standard input and output

| | |
| --- | --- |
| Transport | `open-pointcloud-studio --mcp` as a child process of the client; JSON-RPC 2.0, one message per line; batches are accepted |
| Protocol versions | `2025-11-25`, `2025-06-18`, `2025-03-26`, `2024-11-05` |
| Tools | 152 in this build, listed in [native/MCP.md](../native/MCP.md#tools); a test holds that list to the table of tools, in order |
| Resources | none: the server offers tools only |
| Permissions | the tools drive a window through its command API on 127.0.0.1, with the token of its discovery file in the configuration folder of the user; `tools/list` marks each tool with `readOnlyHint`, `destructiveHint`, `idempotentHint` and `openWorldHint`; the token of a run of an extension accepts only the commands the extension declared and the five that every run may use ([API.md](../native/API.md#extensions)) |
| Changes and undo | `undo_delete` and `redo_delete` over `delete_selection`, `thin`, `colour_from_photos` and `clear_photo_colours`, at most eight edits; what else is not taken back is in [Changes and undo](../native/MCP.md#changes-and-undo) |

`--stdio BINARY` starts `BINARY --mcp` with its own configuration and cache folders and checks:

1. `initialize`: the protocol, the version of the server, tools and no resources;
2. `tools/list`: the count, `status` read-only, `thin` destructive, `bag3d` open-world, and that every input schema refuses unknown arguments;
3. a window with a grid of 1000 points (`start_instance`, then `status`);
4. `thin` 50 keeps 500 points, `undo_delete` brings back 1000, `redo_delete` 500, `undo_delete` 1000 again;
5. `open` of a missing path is a tool error;
6. the command API of the window answers on 127.0.0.1 with the token of its discovery file, and refuses a command without it.

- Local: against the desktop server of a debug build of this work, the handshake and the tool list only: protocol `2025-11-25`, 152 tools, every input schema closed, `status`, `thin` and `bag3d` annotated as above. The whole check against a stand-in server: 14 of 14, which proves the check, not the server. Steps 3 to 6 have not run against the real server, because they start a window, and windows are started by CI only.
- CI: Packages `verify-linux`, step *External MCP client*, on amd64 and arm64, under a virtual display, against the installed `.deb`. This is the first run of thinning, undo and redo through an external client.

### The cloud server, over HTTP

| | |
| --- | --- |
| Transport | Streamable HTTP, `POST /mcp`, answered as JSON; stateless, without a session id |
| Protocol versions | `2025-11-25`, `2025-06-18`, `2025-03-26` |
| Tools | five: `inspect`, `convert`, `section_drawing`, `terrain_mesh`, `surface_mesh`; all read-only and not open-world |
| Resources | none; a result file comes as an embedded resource in the tool result |
| Permissions | a bearer key on every request (401 `TOEGANG_GEWEIGERD` without it); a foreign `Origin` gets 403 `HERKOMST_GEWEIGERD`; no argument is a path: one that names a path is a tool error with `ARGUMENT_ONGELDIG` (400 on the REST routes) |
| Changes and undo | none: nothing persists between calls, so there is nothing to take back |

`--http URL --key KEY` checks that the handshake without the key is refused with 401 `TOEGANG_GEWEIGERD`; with the key, that a foreign `Origin` gets 403 `HERKOMST_GEWEIGERD`, then `initialize` and the five read-only tools; `inspect` of the grid gives 1000 points in `structuredContent`; `convert` to LAZ gives the file as an embedded resource, whose `inspect` gives 1000 points; a `path` argument is a tool error with `ARGUMENT_ONGELDIG`.

- Local: against the container of the [Cloud API](#cloud-api) evidence, with `mcp` 2.3.0: 11 of 11 checks passed. Protocol `2025-11-25`, server `open-pointcloud-studio-api 2026.43.0`, no session, tools and no resources, `result:grid.laz` of 1382 bytes. With a wrong key the check failed, as it should.
- CI: Container `image`, step *External MCP client*.

## AI assistant clients

What is delivered is configuration only: for the desktop server the configuration in the [README](../README.md#mcp-server) and in [Starting it from a client](../native/MCP.md#starting-it-from-a-client), for the cloud server the one in [MCP client](cloud-api.md#mcp-client). There is no installable bundle and no interactive connector.

The connection is checked once with a desktop AI assistant client and once with a command-line AI assistant client, with the owner, in this order: the configuration file used, the transport, the count of the first `tools/list`, one read-only call (`status`), one destructive call (`thin`) confirmed in the client, `undo_delete`, the result and the date. The issue comment identifies the client versions. CI separately exercises the reference MCP SDK.

| Client | Configuration | Transport | `tools/list` | Read-only call | Destructive call | `undo_delete` | Result | Date |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| Claude Desktop | | | | | | | not done | |
| Claude Code 2.1.332 | Project-local stdio entry and isolated test configuration | stdio | 170 distinct tools | `status` identified the 42-point fixture | `thin` with `percent=50` left 21 points | Restored all 42 | Read, edit, undo and per-call approval verified | 25–26 November 2026 |

On Linux amd64 the official command-line client 2.1.332 connected to the checksum-verified 2026.48.0 release binary. The host tool catalogue matched the names in the release server’s `tools/list` response exactly. A separate Studio window loaded a synthetic 7 × 6 grid. The client executed `status → thin → status → undo_delete → status` against that window. The source file’s SHA-256 digest was identical before and after the sequence.

The test used a loopback Messages API fixture to supply a fixed sequence of tool requests, with the three tools pre-authorized for this test. The client connected to the real Studio server and returned its tool results. An interactive approval by a user and a hosted model session were outside this run. The [client setup instructions](../native/MCP.md#starting-it-from-a-client) include the commands to register the server and check a scan.

On 26 November the same Claude Code and Studio releases ran in the default permission mode. Declining the first thin request left 42 points. Approving it once left 21. The next request prompted again and was declined, leaving 21. Approving undo restored all 42. A script operated the terminal prompts and a local Messages API fixture supplied the requests. A separate Studio status call checked each result. The Claude Desktop application still needs its own test. [Permission test record](https://github.com/OpenAEC-Foundation/open-pointcloud-studio/issues/33#issuecomment-7191761623)

## UI and the OpenAEC Style Repo

OpenAEC Blueprint supplies the Classic web styles, offline fonts and React controls, and the native UI crate’s six font files and five-theme colour table. The lockfile records their shared upstream revision. Before packaging Classic, Windows CI checks the copies against their recorded Git object IDs. Maintainers can verify the pins against the private Blueprint checkout. [OpenAEC Blueprint](https://github.com/OpenAEC-Foundation/OpenAEC-Blueprint) · [Blueprint lockfile](../blueprint.lock)

The native controls still use the Iced 0.13.1 snapshot from OpenAEC Style Repo commit `214c01a` (22 October 2026). The window has the five themes of the style book, Light (the default), Forge (dark), OpenAEC (dark), Blueprint and High contrast, and makes its buttons, fields, lists and other controls through the shared styles of `ui_style.rs`, which a test holds. [native/ui/UPSTREAM.md](../native/ui/UPSTREAM.md) lists what the copy holds and its local changes.

The gap, checked on 25 October 2026 by comparing `214c01a` with `main` of the Style Repo (then `287c1ba`): `main` is 12 commits ahead and none behind. Eight of them change `crates/openaec-ui`: `7f9f3c7` moves it to iced 0.14, and `3a4f8ad`, `97f52fb`, `edbdd39`, `19df5a0`, `2c3a86b`, `b54eb8d` and `287c1ba` build on that. Three are the B2 icon set and its review (`111d67f`, `31b556d`, `85a6aaf`), and `234cb10` adds research and evidence.

| Package or token set | Here | Reason |
| --- | --- | --- |
| `openaec-ui` at `214c01a`: the frame (`FrameSlots`), the shell metrics (title 32 px, ribbon tabs 28 px, ribbon 94 px, document strip 30 px, status 22 px), title actions, the settings dialog with its tabs, theme picker and reset confirmation, ribbon groups, rows of the property grid, the document strip and its tabs, the status band, tooltips and the dialog frame | adopted | The shell of the window |
| The five themes with 77 colour fields each | pinned to Blueprint | The desktop reads the generated `tokens.rs` table through `Theme::tokens()`. |
| Inter and Space Grotesk | pinned to Blueprint | The desktop embeds Inter Regular, Medium and SemiBold and Space Grotesk Medium. |
| Semantic icons (`Icon`) and domain icons (`DomainIcon`) | in part | The general tool and explorer icons that were reviewed for this application come from the crate; older command icons are still local vectors |
| The 0.4 design module (`src/design/`) | in the copy, not used by the window | Taken up step by step |
| `openaec-ui` on iced 0.14 (`7f9f3c7`) | not adopted | The desktop application and its 3D view are on iced 0.13.1; moving to 0.14 is a migration of the whole desktop crate. Deferred, and the owner's decision |
| Keyboard focus route, focus groups and tree navigation with the arrow keys (`3a4f8ad`, `97f52fb`, `edbdd39`) | not adopted | Need the crate on iced 0.14 |
| One command model for ribbon, menus and shortcuts, and shortcuts set by the user (`19df5a0`, `2c3a86b`) | not adopted | Need iced 0.14; the application keeps its own commands and its adaptive ribbon |
| Strict number input (`b54eb8d`) | not adopted | Needs iced 0.14 |
| Font distribution | Native and Classic use the same Blueprint revision | The desktop embeds its TTF assets. Classic serves fonts from its local web bundle. |
| `openaec-icons`, the B2 icon set | not adopted | A crate added after the copy was taken |
| The colours of the 3D scene, of drawings and of sheets; the adaptive ribbon; the panels of the application | local | The domain of this application |

### Verification against the 2026.48.0 release

On 25 November 2026 the upstream checker ran against the tagged Studio source and both Style Repo revisions below. Both runs exited with status 1 at `Portable README.md differs`. The checker stops at that first difference. Studio documents its own integration in the crate README. The following independent comparison includes subdirectories under `src/` as well as the assets and licenses. [Upstream checker](https://github.com/OpenAEC-Foundation/OpenAEC-Style-Repo/blob/2eb8a958bbfe864dea81237e8890cf2405620b7d/scripts/check_portable_ui.py)

| Compared with Studio 2026.48.0 | Snapshot base, `214c01a` | Style Repo main on 25 November, `2eb8a95` |
| --- | --- | --- |
| Packaged assets, compared by relative path and bytes | All 150 match | All 150 match. Upstream adds five font files and a font manifest |
| Files under `licenses/` | All five match | All five match. Upstream adds two font license files |
| Rust sources, normalized with rustfmt (edition 2021) | 16 of 22 match | One of the 22 shared paths matches. Upstream has 22 further Rust files |
| Values in `src/tokens.rs` | All 77 named RGBA values match in each of the five themes | The same 385 values match |
| iced dependency | Both pin 0.13.1 | Upstream pins 0.14.0 |

The upstream repository advanced 259 commits from the snapshot base. To reproduce the checker result, place a clean `open-pointcloud-studio` checkout at tag `v2026.48.0` next to the Style Repo checkout. In the latter, check out each revision in turn and run `python3 scripts/check_portable_ui.py`. [Snapshot base](https://github.com/OpenAEC-Foundation/OpenAEC-Style-Repo/tree/214c01a8758850f165f0d620312f8863c5a84ea6/crates/openaec-ui) · [Compared upstream revision](https://github.com/OpenAEC-Foundation/OpenAEC-Style-Repo/tree/2eb8a958bbfe864dea81237e8890cf2405620b7d/crates/openaec-ui) · [Studio release source](https://github.com/OpenAEC-Foundation/open-pointcloud-studio/tree/v2026.48.0/native/ui)

The published Linux amd64 AppImage rendered all five themes under headless Wayland with Mesa lavapipe in an isolated profile. Each `set_theme` call was checked with `status` and a full-window `screenshot`. In each 1278 × 693 image, the most frequent RGB on rows 18, 85, 164 and 680 matched the corresponding title, ribbon, document and status backgrounds (`bg_lighter`, `bg`, `docbar_bg`, `status_bg`). All 20 comparisons passed. After a process restart, `status` still reported the last selected theme, High contrast. In the tagged source, all 21 tests passed with `cargo test --locked -p openaec-ui` from `native/`.

This establishes theme rendering on the sampled bands. Adoption of the newer component APIs and verification of the remaining controls are still open. The existing software-rendered shell baselines cover [Light](../native/design/pointcloud-shell-light.png) and [Forge](../native/design/pointcloud-shell-forge.png).

## Signing per file

Public publication requires verified signing outputs for the Windows application/installer, Windows SDK library, macOS application/disk image, macOS SDK library and Linux OpenPGP manifest. `require-signatures.sh` runs after signing and before the release draft is created or updated; a missing, false or malformed output fails publication even when all platform credentials are absent. An explicit draft-only run warns for every missing proof and cannot publish. The release workflow subsequently checks the downloaded files with the commands of this table, in `verify-release`. The [2026.48.0 release evidence](#published-evidence-checked-25-november-2026) records the results.

The last column lists identities from the 2026.48.0 verification record.

| Files | Signature | Check, as a user | Expected | CI | Identity |
| --- | --- | --- | --- | --- | --- |
| `open-pointcloud-studio.exe`, `OpenCADStudio.exe`, `_x64-setup.exe`, `ops_pointcloud.dll` | Authenticode through the organisation's code-signing account, SHA-256, RFC 3161 timestamp | `Get-AuthenticodeSignature FILE \| Format-List *` | `Status` `Valid`, `TimeStamperCertificate` set | Packages `windows` and SDK `windows`, *Report the signatures*; Release `verify-release` (windows) | Impertio Studio B.V., `7351D01DA9D2044A2C510A5EA68921E07126D48A` |
| `Open Pointcloud Studio.app` and the `.dmg` | Developer ID Application of the organisation, hardened runtime, timestamp; notarized, ticket stapled | `codesign -dvv --verbose=4 FILE`; `spctl --assess --type execute -vv "Open Pointcloud Studio.app"`; `spctl -a -t open --context context:primary-signature -v FILE.dmg`; `xcrun stapler validate FILE.dmg` | `Authority=Developer ID Application`; accepted, `source=Notarized Developer ID`; the ticket validates | Packages `macos`, *Report the signatures*; `verify-macos`; Release `verify-release` (macos-arm64, macos-x86_64) | Team `7KFV4QY98M` |
| The binaries in `_macos-universal.tar.gz` | Developer ID Application, hardened runtime, timestamp; not notarized on their own | `codesign -dvv --verbose=4 FILE` | `Authority=Developer ID Application` | Packages `macos`; Release `verify-release` (macos-arm64, macos-x86_64) | as above |
| `libops_pointcloud.dylib` | Developer ID Application, hardened runtime, timestamp; notarized (a library cannot be stapled; the notary service keeps the ticket) | `codesign -dvv --verbose=4 lib/libops_pointcloud.dylib` | `Authority=Developer ID Application`; the notarytool record says `Accepted` | SDK `macos`, *Sign and notarize the library*; Release `verify-release` (macos-arm64, macos-x86_64) | as above |
| `.deb`, `.AppImage`, `_linux-*.tar.gz` and the two Linux archives of the C library | build attestation through Sigstore, kept by GitHub | `gh attestation verify FILE --repo OpenAEC-Foundation/open-pointcloud-studio --signer-workflow OpenAEC-Foundation/open-pointcloud-studio/.github/workflows/release.yml` | verified; the output names the tag | Release `publish`, *Attest the Linux packages*; `verify-release` (linux) | `.github/workflows/release.yml@refs/tags/v2026.48.0` |
| `SHA256SUMS` | the checksums of every package and archive of the release, always | `sha256sum --ignore-missing -c SHA256SUMS` | `OK` for each file downloaded | Release `publish`, *Write SHA256SUMS*; `verify-release` (linux) | none |
| `SHA256SUMS.asc` and an `.asc` for each AppImage | OpenPGP, detached and armoured, by the organisation's key | `gpg --verify SHA256SUMS.asc SHA256SUMS` | a good signature by the published fingerprint | Release `publish`, *Sign SHA256SUMS and the AppImages*; `verify-release` (linux) | `13F6D414ADEE4ED4CD09AC60601D86C93C504D29` |
| Each release package and the verification report | a `.sha256` beside it | `sha256sum -c FILE.sha256` | `OK` | Release `publish`, *Check that the release is complete* | none |
| The image | pushed by its digest; build attestation, stored with the image in the registry | `gh attestation verify oci://ghcr.io/openaec-foundation/open-pointcloud-studio-api@sha256:DIGEST --repo OpenAEC-Foundation/open-pointcloud-studio` | verified; `docker pull` by the version gives that digest | Release `image`, *Attest the image*; `verify-release` (linux) | [2026.48.0 image digest](#published-evidence-checked-25-november-2026) |
| Windows installer and Linux AppImages offered by OpenAEC Installer | Detached minisign signatures | See the versioned `latest.json` and package `.sig` files | Valid package signatures | Release workflow | Minisign key ID `E4BEB7C773769126` |

Historical evidence from the October audit:

- Local: `bash native/packaging/test-scripts.sh` passed, 86 ok: the release notes with and without the digest of the image, an OpenPGP signature and signed libraries; pruning a draft while keeping the signatures; `signature-assets.sh`; `sign-linux.sh` without a key (it signs nothing and says so), with a throwaway key (it signs and verifies) and with a wrong fingerprint (refused). In the review of the release wiring, a key exported as a signing subkey only signed and verified with either fingerprint, and `actionlint` 1.7.12 found nothing in the six workflows of `386c863`.
- Earlier releases: the notes of 0.9.5 say that its installer and application carry a valid code signature, as the run that built them found. This record has not checked the published 0.9.5 files itself. The macOS files of 0.9.5 are signed ad hoc and not notarized.
- Not run: no file of this work has been signed with the organisation's certificates or keys yet. The Developer ID signing and notarization of the macOS files, the library included, is first proven by a release run with the organisation's secrets.
- CI: the release run (Packages, SDK) and the tag run (`publish`, `image`, `verify-release`, `verification-record`).
- Owner: confirm that the Windows signing secrets and the six `APPLE_*` secrets are set for the organisation. For the OpenPGP signatures ([style book #10](https://github.com/OpenAEC-Foundation/OpenAEC-style-book/issues/10)): an organisation key with an ed25519 signing subkey and the primary key kept offline; the secrets `OPENAEC_GPG_PRIVATE_KEY` (the armoured secret subkey) and `OPENAEC_GPG_PASSPHRASE` and the variable `OPENAEC_GPG_FINGERPRINT` of the organisation; the public key on keys.openpgp.org and on the website; and who holds the primary key, where its offline copy is kept and when it expires. Until then `sign-linux.sh` signs nothing and the notes name no signature.

### Public signing key from 2026.45.1

When Linux signing is configured, the release carries
`open-pointcloud-studio-signing-key.asc`. Inspect it with
`gpg --show-keys --with-fingerprint open-pointcloud-studio-signing-key.asc`
and compare the fingerprint in the release notes before importing it with
`gpg --import open-pointcloud-studio-signing-key.asc`. Then verify
`SHA256SUMS.asc` and the AppImage signatures as above. The public key is also
covered by `SHA256SUMS`; it contains no secret key material.

The verification workflow uses an empty keyring and requires the configured
fingerprint to match both the bundled public key and the validated signature.
It needs no keyserver. This addresses the 2026.44.1 verification failure,
where fetching the configured key from keys.openpgp.org returned no data.

### Rechecking published macOS files

`Recheck published macOS release` can verify an existing signed CalVer
release without rebuilding, resigning or moving its tag. It authenticates
the release manifest with the pinned OpenPGP key, checks the Mac file
hashes, and requires Gatekeeper, ticket validation, strict code signatures,
the native application version and the C SDK to pass on macOS 26 Intel.
The pre-publication installer test still covers macOS 15 Intel.

The change avoids the documented
[macOS 15 Intel CloudKit connection failure](https://github.com/actions/runner-images/issues/14924).
It applies GitHub's workaround on the ephemeral Intel runner: block UDP/443
so Apple's ticket service uses HTTPS over TCP, retaining TLS validation.
Ticket validation retries only that specific network error, with a bounded
delay; invalid tickets and exhausted retries fail. Set `publish_record` to
true to refresh the diagnostic record after success. The workflow preserves
the original source commit and the other platform records, confirms their
successful jobs, and links both the original and corrective runs. Package
files are unchanged. The default leaves the new record as an artifact.
Package-script tests cover a fresh keyring, a wrong fingerprint, a modified
AppImage and an exported secret signing subkey with its primary key offline.

## Deployment on AWS

Status: **prepared, not deployed.** The definition is [deploy/aws](../deploy/aws/README.md): a CloudFormation template, `cloud-api.yaml`, and `deploy.sh`, which makes a change set to look at and executes it only with `--execute`.

**Runtime: Amazon ECS on AWS Fargate, behind an Application Load Balancer.** Not AWS Lambda, for these reasons ([Why ECS on Fargate](../deploy/aws/README.md#why-ecs-on-fargate)):

- Size: a call carries the point-cloud file in its body, up to 64 MiB. A synchronous Lambda invocation takes at most 6 MB and an API Gateway REST API 10 MB; the load balancer sets no limit on the body.
- Time: a call may compute for up to 300 s; the idle timeout of the load balancer is set to 330 s.
- Disk: every call works in a folder of its own, which can take gigabytes; the ephemeral storage of a Fargate task goes up to 200 GiB.
- One roll-out: the shared HTTP contract of the OpenAEC SuperCloud names containers on ECS with Fargate for its services.

What the template creates ([the full table](../deploy/aws/README.md#what-the-template-creates)):

- Network: a VPC of its own with two public subnets in two availability zones and no NAT gateway; the tasks are reached only from the load balancer.
- Load balancer: HTTPS on 443 with TLS 1.2 and 1.3 and the certificate of the host name, a redirect from 80; `/v1/*` and `/mcp` go to the service, any other path gets a fixed JSON 404 as the service answers itself.
- Health: the target group asks `GET /v1/health` every 30 s with a timeout of 10 s, and the container runs `open-pointcloud-studio-api --health-check`; the deployment circuit breaker rolls a failed deployment back.
- Logs: one JSON object per line in the log group `/openaec/open-pointcloud-studio-api`, kept 30 days; requests name the first eight digits of the hash of their key, never the key or a body.
- Configuration and secrets: the image by its digest; the limits as parameters; the hashes of the keys from a Secrets Manager secret into `OPENAEC_API_SLEUTELS`. The template has no setting that starts the service without keys, and the service refuses open access when it sees the variables of ECS.
- IAM: an execution role with an inline policy only, to write to the log group and read the named secrets; no managed policy, and no task role, because the service calls no AWS service.
- Limits and storage: 4 vCPU and 8 GiB by default, 50 GiB of ephemeral storage, a read-only root, `/work` for the work folders, user 10001; the service checks at start that its worst case fits the memory ([Limits](cloud-api.md#limits)).

Evidence:

- Local: the reproducible headless build is the image of the [Cloud API](#cloud-api) evidence, and the container ran as the task definition runs it: read-only root, `/work`, user 10001, a key. `bash deploy/aws/test-deploy.sh`: 7 of 7, with a stand-in for the AWS command line, which was checked to come first on the path, so no real AWS command ran. In the work on the deployment definition, `cfn-lint` 1.58.0 found nothing in the template and caught a broken copy of it (E3002); the template is unchanged since.
- CI: Container `aws-template`: `cfn-lint` pinned with hashes, the check that the template never starts the service open, and `test-deploy.sh`. No workflow has AWS credentials or deploys.
- Owner, in this order ([What the owner provides](../deploy/aws/README.md#what-the-owner-provides)): an AWS account and a region with the AWS command line signed in; a certificate of AWS Certificate Manager for the host name in that region; the secret with the hashes of the keys (its full ARN, which the execution role matches with its random suffix); the image published by a tag run and the package made public, or a registry secret; the go for the deployment, about USD 170 to 180 a month. Then `deploy.sh` without and with `--execute`, the DNS record of the host name pointed at `LoadBalancerDnsName`, and `smoke.sh` against the host name.

Record of the deployment, to fill in:

```text
Date:
Region and stack:
Image:             ghcr.io/openaec-foundation/open-pointcloud-studio-api@sha256:
deploy.sh:         change set looked at; executed
smoke.sh:          checks passed, with --load
Volume ownership:  /work and /work/tmp writable by user 10001 (yes, or the init-container fallback)
```

## The requirements of issue #33

The entries below retain the original audit and its subsequent updates. The [issue checklist](https://github.com/OpenAEC-Foundation/open-pointcloud-studio/issues/33) records current acceptance.

**1. Capability matrix with runtimes, architectures and stable or prerelease versions; reasons for what does not apply.**

The [published matrix for v2026.48.0](https://github.com/OpenAEC-Foundation/open-pointcloud-studio/issues/33#issuecomment-7217084160) records the supported systems, processors, release channels and runtime limits. The [capability matrix](#capability-matrix) also lists package names and introduction versions.

**2. The artifacts verified on clean machines, recorded for one release.**

- The [clean machines record](#clean-machines) includes the automated installation and viewer checks and the template for the outstanding manual test.
- CI: Packages `windows`, `verify-linux` and `verify-macos` in the release run; Release `verify-release` and `verification-record` in the tag run.
- Open: Windows Sandbox or a clean virtual machine, switched on by the owner, and the check by hand on each system.

**3. The library boundary, entry points, version and compatibility policy, licence, and an example of an outside program.**

- Now: [docs/library.md](library.md), `native/examples/rust-consumer` and the local results of [Library boundary](#library-boundary).
- CI: CI `native`; SDK `linux` on amd64, *Build and run the Rust consumer*, and on `main` by its git address.
- Open: the owner confirms LGPL-3.0-or-later for the service and the library.

**4. The native library: a DLL with documented exports, ABI, buffer and error rules, and its Linux equivalent.**

- Now: `native/sdk` with the header, the 15 functions of ABI 1.0, the four archives of the release in `expected-assets.sh`, the notes, `SHA256SUMS` and the attestations, and the local results of [Library boundary](#library-boundary).
- CI: SDK `linux`, `windows`, `macos` and `macos-x86_64`; Release `publish` and `verify-release`.
- The four SDK archives were published. The [December release checks](#published-evidence-checked-21-december-2026) record the current evidence.

**5. A headless API with its interface contract, authentication and errors, and a reproducible smoke test.**

- Now: `native/server`, [docs/cloud-api.md](cloud-api.md), `deploy/cloud-api` and the local results of [Cloud API](#cloud-api).
- CI: Container `image`.
- Open: the owner confirms English `melding` and `remedie`, and gives the go to propose the extensions on style book #12.

**6. The product MCP server verified with an external client: transport, tools and resources, permissions, changes and undo.**

- Now: [MCP verification record](#mcp-verification-record): the cloud server 11 of 11 locally; the desktop server only its handshake and tool list locally.
- CI: Packages `verify-linux`, *External MCP client* (the first run of thinning, undo and redo from outside); Container `image`, *External MCP client*.
- Open: the go for the comment on the issue.

**7. The connection of a desktop and a command-line AI assistant client; an installable bundle tracked apart from an interactive connector.**

- Now: configuration only, see [AI assistant clients](#ai-assistant-clients); no bundle, no connector.
- CI: nothing; the client of CI is no assistant client.
- The remaining client check is the Claude Desktop application. The table above records the completed CLI tests.

**8. The UI and its relation to the current packages and tokens of the OpenAEC Style Repo, themes and component conventions.**

The 2026.48.0 check covers the source snapshot, shared assets and theme values, the 21 UI crate tests and four rendered bands in each theme. The upstream snapshot checker was run against both revisions. The iced 0.14 migration and wider component parity remain open. [Verification and reproduction](#verification-against-the-2026480-release)

**9. Signing verified on the files of a release, updater signatures apart, with signer or public key, command and result.**

The published v2026.48.0 report records timestamped Windows signatures, macOS Developer ID and notarization checks, and the Linux OpenPGP checks. The installed Windows uninstaller was unsigned. The separate OpenAEC Installer needs the product key in its released catalogue to verify the three Minisign-signed update packages. [Release checks and identities](#signing-per-file) · [Installed Windows files](https://github.com/OpenAEC-Foundation/open-pointcloud-studio/issues/39#issuecomment-7165929722) · [Updater verification](https://github.com/OpenAEC-Foundation/open-pointcloud-studio/issues/39#issuecomment-7222213458)

On 28 November 2026, the eight published Linux files (AppImage, DEB, application archive and C SDK for each of amd64 and arm64) passed GitHub attestation verification against the release workflow, tag and source commit. Each signed statement included the downloaded file's name and SHA-256. Running the same SDK check with the earlier tag `v2026.45.1` failed the source-ref check. To repeat the check for a downloaded file, set `file` to its path and run

```sh
repo=OpenAEC-Foundation/open-pointcloud-studio
gh attestation verify "$file" --repo "$repo" \
  --signer-workflow "$repo/.github/workflows/release.yml" \
  --source-ref refs/tags/v2026.48.0 \
  --source-digest 101bf37cf661622732bdb42c76876bae95f0d259
```

**10. The cloud deployment: runtime, headless build, deployment definition, configuration and secrets, access, health and logging, and a smoke test in the deployment.**

- Now: [Deployment on AWS](#deployment-on-aws), prepared and linted, not deployed.
- CI: Container `aws-template`. No workflow deploys.
- Open: the account, the certificate, the secret and the go of the owner, then `deploy.sh --execute` and `smoke.sh` against the service with the volume ownership recorded. This requirement stays open until then.

**11. Versioned evidence for each requirement before it is ticked.**

- Now: this document, and the verification record that the tag run attaches to its release.
- CI: the tag run.
- The December release verification is linked above. Manual clean-machine tests, the Claude Desktop connection and the hosted AWS smoke test remain open on the [issue checklist](https://github.com/OpenAEC-Foundation/open-pointcloud-studio/issues/33).

## Open items and deferred work

Before a release:

- The draft run of the release workflow on this branch: every job green, no image pushed, the notes saying the image comes with the release, the four archives of the C library and `SHA256SUMS` on the draft, and none of the archive names matching a download button of the foundation's website (checked locally against the expected list on 25 October 2026; to repeat on the real list of the draft).
- The version: the release is numbered 2026.44.0, after ISO week 44, which began on 26 October 2026.
- The owner: the signing secrets confirmed, the static C runtime of the Windows programs confirmed (or, if Open CAD Studio does not build with it, the runtime libraries carried beside the programs instead), the creation of packages by the workflows allowed for the organisation, and the go for the tag run.

After the tag run: the identities in [Signing per file](#signing-per-file), the results in [Clean machines](#clean-machines), the package of the image made public, the client checks, and the deployment.

Known gaps of this work:

- The SDK workflow does not run on a pull request that changes only `native/core`; the CI workflow tests the core on all three systems then, and the SDK workflow runs on every push to `main`.
- The image is pushed before the signing gate of the release, so a failing gate leaves an image without a tag; a failing tag step after publication needs `crane tag IMAGE@DIGEST VERSION` by hand.
- A failing `hdiutil` or `cc` in the macOS part of `verify-release` ends that part without a line in the record.

Deferred:

- Cloud API: closed mesh, face detection and mesh conversion, once their one-file path is in `ops`; one shared thinning function; merging; photos and texture meshes; raw bodies, an object store and asynchronous jobs, which need a change of the shared contract first; stopping a conversion; sign-in with the OpenAEC account; an arm64 image; autoscaling, a web application firewall and access logs.
- C library: section drawings and meshes; progress and stopping of an export (a minor version); static archives in the release; a .NET wrapper; pkg-config and CMake files.
- MCP: tool names in the form of style book #8; the error format of the desktop server as the shared triple, which would break clients of API revision 11; an installable bundle; an interactive connector (style book #9).
- UI: the move to iced 0.14 and the current packages of the Style Repo; a CI check of the copy.

# 15arh05intosh — Lenovo Legion 5 15ARH05 / R7000 2020 Hackintosh (`macos-26-tahoe`)

OpenCore `1.0.8` EFI + declarative Rust maintenance CLI (`efisync`) for the **Lenovo Legion 5 15ARH05 / Legion R7000 2020** (`82B5`, motherboard `LNVNB161216`).

- **Primary GPU profile (`nvidia`)**: **NVIDIA Turing Mobile dGPU** (GTX 1650 / GTX 1650 Ti / RTX 2060) via BIOS **Discrete Graphics** MUX switch + [`nullmoth/nvidia-macos-driver`](https://github.com/nullmoth/nvidia-macos-driver) (Metal 3, external HDMI/DP).
- **Secondary fallback (`igpu`)**: **AMD Radeon Vega Mobile** (`1002:1636`) via BIOS **Switchable Graphics** + `NootedRed.kext`.
- **Safe installer profile (`install`)**: Basic UEFI GOP framebuffer for clean first-boot macOS 26 Tahoe installation.
- **Multi-OS Dual Boot**: Supports macOS alongside **Linux** (`OpenLinuxBoot.efi` + `btrfs_x64.efi`) and **Windows**.

---

## Branching Strategy

Branches follow the target macOS release so users can check out a known-good tree for their OS version:

| Branch | Target macOS | Status |
| :--- | :--- | :--- |
| **`macos-26-tahoe`** *(default)* | **macOS 26 Tahoe** (final native x86\_64 macOS) | Active / Supported |
| `macos-27-goldengate` *(future)* | **macOS 27 GoldenGate** (experimental via [`nullmoth/liberator`](https://github.com/nullmoth/liberator)) | Planned |

---

## Supported Hardware Matrix (`15ARH05` / `R7000 2020`)

| Component | Supported Variants | Driver / Strategy |
| :--- | :--- | :--- |
| **CPU** | AMD Ryzen 5 4600H (6C/12T) & Ryzen 7 4800H (8C/16T) | `AMD_Vanilla` + Darwin `25.4.0+` Tahoe patch (set `--cores 6` or `--cores 8`), `ForgedInvariant`, `AppleMCEReporterDisabler`, `SMCProcessorAMD`, `RestrictEvents` |
| **Discrete GPU** | NVIDIA Turing Mobile (GTX 1650, GTX 1650 Ti, RTX 2060) | [`nullmoth/nvidia-macos-driver`](https://github.com/nullmoth/nvidia-macos-driver) v3.4+ (BIOS Discrete Graphics mode) |
| **Integrated GPU** | AMD Radeon Vega Mobile (`1002:1636`) | `NootedRed.kext` (`igpu` profile only; requires BIOS UMA VRAM >= 1 GB) |
| **Internal Display** | Built-in eDP (60 Hz / 120 Hz / 144 Hz FHD) | `NVRMFB` (`nvidia` profile) or `SSDT-PNLF.aml` + `BrightnessKeys` (`igpu` profile) |
| **NVMe Storage** | Standard macOS-compatible NVMe (WD, Kingston, Sabrent, etc.) | `NVMeFix.kext` + `Innie.kext`. Incompatible OEM drives in slot `GPP1` (e.g., Samsung PM981/PM981a, SK hynix PC611) can be hidden from macOS via `--disable-nvme-gpp1` |
| **Wi-Fi** | Intel Wi-Fi 6 AX200 (`8086:2723`) | `laobamac/itlwm` `AirportItlwmTahoe.kext` (`itlwm_he=1`) |
| **Bluetooth** | Intel AX200 BT (`8087:0029`) | `emulatorchen/IntelBluetoothFirmware` + `hexxyan/BlueToolFixup-FixA2DP` + `-btlfxa2dpcheck` |
| **Ethernet** | Realtek RTL8111/8168 (`10ec:8168`) | `RealtekRTL8111.kext` |
| **Audio** | Realtek ALC257 (`10ec:0257`) | `laobamac/SimpleHDA.kext` (`MinKernel 25.0.0`) + `AppleALC.kext` (`alcid=101`) |
| **Touchpad** | Synaptics / I2C HID (`SYNA2BA6`) | `VoodooI2C.kext` + `VoodooI2CHID.kext` (`-vi2c-force-polling`) + `SSDT-XOSI.aml` |
| **Keyboard / EC** | PS/2 + ITE 8910 + Lenovo EC / Battery | `VoodooPS2Controller`, `YogaSMC`, `ECEnabler`, `SMCBatteryManager` |

---

## Quickstart (`efisync`)

### Option A — Download Prebuilt Release (No Rust Required)
Download the latest release from [GitHub Releases](https://github.com/vladsendrix/15arh05intosh/releases):
- **`15arh05intosh-usb-kit-<branch>-<version>.zip`**: All-in-one USB installer kit containing the precompiled `efisync` binary, `EFI/`, `config/`, `manifest.toml`, `vendor/Kexts/`, `tools/macrecovery/`, and install docs. Unzip it and run `./efisync` directly.
- **`efisync-<version>-x86_64-linux.tar.gz`**: Standalone Linux `x86_64` `efisync` CLI binary.

### Option B — Build From Source
Requires `rustc` / `cargo`:

```bash
cargo build --release --manifest-path tools/efisync/Cargo.toml
```
*(After building from source, invoke `./tools/efisync/target/release/efisync` wherever `./efisync` is shown below.)*

### 1. Keep OpenCore & Kexts Up to Date
```bash
# Check upstream releases, pinned forks, and NullMoth driver/Liberator releases
./tools/efisync/target/release/efisync check

# Download & verify SHA-256 updates (protects pinned forks and vendor/Kexts)
./tools/efisync/target/release/efisync update
```

### 2. Match Your CPU Core Count
The repository defaults to **6 cores** (Ryzen 5 4600H). If your Legion 5 has a **Ryzen 7 4800H (8 cores)**, run:
```bash
./tools/efisync/target/release/efisync amd-patches --cores 8
```
*(Or `--cores 6` for Ryzen 5 4600H.)*

### 3. Generate Your Private SMBIOS & Build a Profile
```bash
cp smbios.example.toml smbios.local.toml
# Edit smbios.local.toml with credentials generated via GenSMBIOS or OCAT
```

Build and validate your chosen profile:
```bash
# Initial macOS 26 Tahoe installer USB (safe UEFI GOP framebuffer)
./tools/efisync/target/release/efisync build --profile install
./tools/efisync/target/release/efisync verify --profile install --cores 6   # use --cores 8 on 4800H

# Primary desktop profile (NVIDIA Turing + NullMoth)
./tools/efisync/target/release/efisync build --profile nvidia
./tools/efisync/target/release/efisync verify --profile nvidia --cores 6

# Fallback profile (AMD Vega iGPU + NootedRed)
./tools/efisync/target/release/efisync build --profile igpu
./tools/efisync/target/release/efisync verify --profile igpu --cores 6
```
Add `--disable-nvme-gpp1` to `build` if your `GPP1` M.2 slot holds an incompatible OEM NVMe (such as Samsung PM981/PM981a or SK hynix PC611) that causes macOS boot panics.

---

## Pinned Forks & Security Hygiene

`manifest.toml` keeps critical laptop-specific forks separated from standard upstream releases:
- **Pinned Forks** (`laobamac/SimpleHDA`, `laobamac/itlwm`, `emulatorchen/IntelBluetoothFirmware`, `hexxyan/BlueToolFixup-FixA2DP`): updated only from their fork repositories.
- **Pinned Local** (`vendor/Kexts/`: `GenericUSBXHCI.kext`, `USBMap.kext`, `AMFIPass.kext`, `AppleMCEReporterDisabler.kext`, `CtlnaAHCIPort.kext`): never overwritten by upstream releases.
- **SMBIOS Guard**: Enable the local pre-commit hook with `git config core.hooksPath .githooks`. `efisync scrub --check` prevents real serials/MLB/UUID/ROM from being committed.

See [`docs/BIOS-AND-INSTALL.md`](./docs/BIOS-AND-INSTALL.md) for the complete BIOS checklist, USB creation steps, NullMoth NVIDIA setup, dual-boot integration, and future macOS 27 GoldenGate notes.

---

## Credits & Acknowledgments

- [Acidanthera](https://github.com/acidanthera) for OpenCorePkg, Lilu, VirtualSMC, AppleALC, NVMeFix, VoodooPS2, RestrictEvents, BrightnessKeys, and OcBinaryData
- [AMD-OSX](https://github.com/AMD-OSX/AMD_Vanilla) for AMD Vanilla kernel patches
- [NullMoth Systems](https://github.com/nullmoth) for [`nvidia-macos-driver`](https://github.com/nullmoth/nvidia-macos-driver) and [`liberator`](https://github.com/nullmoth/liberator)
- [Emilelu](https://github.com/Emilelu/Hackintosh-EFI-Lenovo-Legion-R7000-2020-Legion5-15ARH05-Ryzen-7-4800H) & SimpleKaruzi for foundational Legion 5 15ARH05 / R7000 2020 ACPI & Tahoe findings
- [ChefKiss](https://git.chefkiss.dev/AppleHax) (`NootedRed`, `ForgedInvariant`), [laobamac](https://github.com/laobamac) (`SimpleHDA`, `itlwm`, Darwin `25.4+` patch), [emulatorchen](https://github.com/emulatorchen/IntelBluetoothFirmware), [hexxyan](https://github.com/hexxyan/BlueToolFixup-FixA2DP), [VoodooI2C](https://github.com/VoodooI2C/VoodooI2C), [Mieze](https://github.com/Mieze/RTL8111_driver_for_OS_X), and [zhen-zen](https://github.com/zhen-zen/YogaSMC)

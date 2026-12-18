# Lenovo Legion 5 15ARH05 / R7000 2020 — BIOS, USB Creation, Dual-Boot & NullMoth Guide

This guide covers installing **macOS 26 Tahoe** on any **Lenovo Legion 5 15ARH05 / Legion R7000 2020** (`82B5`, board `LNVNB161216`) using either the **NVIDIA Turing dGPU** (`nullmoth/nvidia-macos-driver`, primary) or **AMD Vega iGPU** (`NootedRed`, fallback).

---

## 1. Storage & NVMe Planning

The 15ARH05 has two M.2 NVMe slots:
- **Slot `GPP1` (`02:00.0`)** and **Slot `05:00.0`**.
- **macOS-compatible NVMe SSDs** (Kingston A2000, WD SN570/SN750, Sabrent, etc.) work cleanly with `NVMeFix.kext`.
- ⚠️ **Incompatible OEM drives** (such as **Samsung PM981 / PM981a** or **SK hynix PC611**) often trigger `IONVMeFamily` timeouts or APFS/TRIM kernel panics under macOS.
  - If an incompatible NVMe sits in slot **`GPP1` (`02:00.0`)** and you install macOS onto a compatible NVMe in the second slot (for example, keeping Linux/Windows on the OEM drive and macOS on a second SSD), pass `--disable-nvme-gpp1` to `efisync build` to hide the `GPP1` drive from macOS while keeping it accessible to Linux/Windows:
    ```bash
    ./tools/efisync/target/release/efisync build --profile install --disable-nvme-gpp1
    ```

---

## 2. BIOS Setup (Press `F2` at Boot)

- **Secure Boot:** `Disabled`
- **Graphics Device:**
  - **`Discrete Graphics`** for **`install`** and **`nvidia`** profiles *(routes the internal eDP panel directly to the NVIDIA GPU so Optimus/hybrid mux limitations do not apply)*.
  - **`Switchable Graphics`** + **UMA Frame Buffer Size >= 1G (2G recommended)** if using the **`igpu` (`NootedRed`)** fallback profile.
- **AMD Platform Security Processor / TPM:** Optional (disabled or enabled both work).
- **AMD SVM (Virtualization):** Optional (leave enabled if using Linux KVM or Windows virtualization).
- **Above 4G Decoding & CSM (for NullMoth NVIDIA):** NullMoth requires **Above 4G Decoding ON** and **CSM OFF**. Where Legion BIOS hides Above 4G Decoding, NullMoth automatically handles small-BAR fallback with a startup settling delay, or advanced users can inspect hidden AMD CBS options with Smokeless-UMAF.

---

## 3. Configure CPU Core Count & Private SMBIOS

1. **Match your CPU core count** (the default `config/base.plist` ships patched for **6 cores / Ryzen 5 4600H**):
   - **Ryzen 5 4600H (6C/12T):** `--cores 6`
   - **Ryzen 7 4800H (8C/16T):** run:
     ```bash
     ./tools/efisync/target/release/efisync amd-patches --cores 8
     ```
2. **Generate private SMBIOS credentials** (booting with empty serials causes Setup Assistant to crash):
   ```bash
   cp smbios.example.toml smbios.local.toml
   ```
   Generate a fresh `MacBookPro16,1` (`nvidia`) or `MacBookPro16,2` (`igpu`) identity with [GenSMBIOS](https://github.com/corpnewt/GenSMBIOS) or [OCAuxiliaryTools](https://github.com/ic005k/OCAuxiliaryTools) and fill in `smbios.local.toml`:
   - `system_product_name = "MacBookPro16,1"`
   - `system_serial_number = "<generated>"`
   - `mlb = "<generated>"`
   - `system_uuid = "<generated>"`
   - `rom = "112233445566"` *(replace with your own wired NIC MAC without colons — check via `ip link` on Linux or `getmac` on Windows)*

---

## 4. Build the macOS 26 Tahoe Recovery USB

### Step A — Download Recovery Image (`macrecovery.py`)
Works directly from Linux, Windows, or macOS (Python 3 required, no existing Mac needed):

```bash
mkdir -p .cache/recovery
python3 ./tools/macrecovery/macrecovery.py download \
  -b Mac-E1008331FDC96864 \
  -m 00000000000000000 \
  -os latest \
  -o .cache/recovery/com.apple.recovery.boot
```
*(Board `Mac-E1008331FDC96864` maps to `MacBookPro16,1` / Tahoe `26.7` in `tools/macrecovery/boards.json`; `Mac-27AD2F918AE68F61` for `MacPro7,1` also works.)*

### Step B — Build & Verify the Safe `install` Profile
```bash
./tools/efisync/target/release/efisync build --profile install
./tools/efisync/target/release/efisync verify --profile install --cores 6   # use --cores 8 for 4800H
```
*(Add `--disable-nvme-gpp1` to `build` if needed.)*

### Step C — Prepare the USB Drive (`>= 8 GB`)
On Linux, identify your USB device carefully with `lsblk -o NAME,SIZE,MODEL,TRAN` and replace `/dev/sdX` below (**double-check the device name to avoid wiping another disk**):

```bash
sudo wipefs -a /dev/sdX
sudo parted -s /dev/sdX mklabel gpt mkpart EFI fat32 1MiB 100% set 1 esp on
sudo mkfs.fat -F 32 -n OPENCORE /dev/sdX1

sudo mkdir -p /mnt/oc-usb
sudo mount /dev/sdX1 /mnt/oc-usb
sudo cp -r ./EFI /mnt/oc-usb/
sudo cp -r ./.cache/recovery/com.apple.recovery.boot /mnt/oc-usb/
sync
sudo umount /mnt/oc-usb
```
*(On Windows/macOS: format the USB drive as GUID Partition Map + FAT32 and copy both `EFI/` and `com.apple.recovery.boot/` to the root of the partition.)*

---

## 5. Install macOS 26 Tahoe

1. Connect Ethernet (recommended; Intel AX200 Wi-Fi via `AirportItlwmTahoe` is also included).
2. Reboot, press **`F12`**, and boot from the USB drive.
3. Select the macOS Recovery entry in OpenCore's picker.
4. Open **Disk Utility** → View → **Show All Devices** → select your target partition/drive → Erase as **APFS (GUID Partition Map)** → run **Install macOS Tahoe**.
5. Complete macOS Setup Assistant until you reach the Desktop.

---

## 6. Enable NVIDIA Acceleration (`nullmoth/nvidia-macos-driver`)

Once macOS 26 Tahoe boots to the desktop cleanly:

1. Rebuild OpenCore with the **`nvidia`** profile and copy the updated `EFI/OC/config.plist` to your EFI partition:
   ```bash
   ./tools/efisync/target/release/efisync build --profile nvidia
   ./tools/efisync/target/release/efisync verify --profile nvidia --cores 6   # use --cores 8 for 4800H
   ```
   This enables `nvfb=1 nvaccel=1 nvfbheads=4 -nvkmsnosmooth amfi_get_out_of_my_way=0x1 amfi=0x80 ipc_control_port_options=0`, sets `csr-active-config = 430A0000` (`0x0A43`), keeps `SecureBootModel = Disabled`, and leaves `SSDT-Disable_GPU_GPP0.aml` + `NootedRed.kext` disabled.
2. Reboot with the `nvidia` profile active.
3. Inside macOS, download the latest **`1401-Mac-<version>.dmg`** or **`nullmoth-nvidia-<version>.tar.gz`** from [`nullmoth/nvidia-macos-driver` Releases](https://github.com/nullmoth/nvidia-macos-driver/releases):
   - **1401 app:** Open `1401` and click **Install**.
   - **Manual tarball:**
     ```bash
     tar -xzf nullmoth-nvidia-*.tar.gz && cd pkgroot
     shasum -a 256 -c SHA256SUMS
     sudo ./install.sh
     sudo shutdown -r now
     ```
4. After rebooting, open **System Settings → Privacy & Security**, **Allow** the NullMoth extensions, and **reboot once more**.
5. Verify acceleration in Terminal:
   ```bash
   kmutil showloaded --list-only | grep nullmoth
   system_profiler SPDisplaysDataType | head -n 25
   ```
   Confirm all 4 kexts (`NVRM`, `NVAccel`, `NVRMFB`, `NVRMAGDC`) are loaded and your NVIDIA card reports **Metal: Supported**.

### NullMoth Troubleshooting Notes
- **Flashing cursor / desktop redraw artifacts:** Add `-nvrmnoflip` to `boot_args` in `config/profiles/nvidia.toml`, rebuild `config.plist`, and reboot.
- **Black screen / recovery:** The `Builtin` OpenCore picker shows **1401: Start once without NVIDIA driver** and **1401: Remove NVIDIA driver**, or boot Recovery Terminal and run:
  `nvram 7C436110-AB2A-4BBB-A880-FE41995C9F82:nullmoth-remove=1`.
- **Spotlight stuttering on Tahoe:** If Finder or right-click menus stutter, run `sudo mdutil -a -i off` and add `/Applications` to Spotlight Privacy.

---

## 7. Internal ESP & Dual-Boot Setup

Once USB booting works reliably:
1. Back up your existing internal EFI System Partition first.
2. Copy `EFI/BOOT/BOOTx64.efi` and `EFI/OC/` to your internal ESP (or register OpenCore alongside your existing Linux/Windows EFI bootloader via `efibootmgr` / firmware boot order).
3. `OpenLinuxBoot.efi`, `btrfs_x64.efi`, and `HfsPlus.efi` are enabled with `ScanPolicy = 0` and `LauncherOption = Full`, so OpenCore can auto-discover macOS, Linux, and Windows from one picker. *(If you use an ext4 Linux `/boot`, add `ext4_x64.efi` from `OcBinaryData` / `Ext4Dxe.efi` from `OpenCorePkg` to `manifest.toml` and `config/base.plist`.)*

---

## 8. Fallback (`igpu` / `NootedRed`) & Future macOS 27 (`Liberator`)

### Switching to AMD Vega iGPU (`igpu`)
1. In BIOS (`F2`), set **Switchable Graphics** and **UMA Frame Buffer Size >= 1G (2G recommended)**.
2. Build with `./tools/efisync/target/release/efisync build --profile igpu`.
3. Inside macOS, apply the CoreMedia preference fix to avoid wallpaper/video-decode hangs:
   ```bash
   sudo defaults write /Library/Preferences/com.apple.coremedia allowMetalTransferSession -bool NO
   sudo chmod 644 /Library/Preferences/com.apple.coremedia.plist
   ```

### Future macOS 27 GoldenGate Testing (`nullmoth/liberator`)
- Requires a working **macOS 26 Tahoe + `nvidia` profile**, **~92 GB free APFS space**, and **wired Ethernet** (`RealtekRTL8111.kext`; Intel AX200 Wi-Fi/Bluetooth are not yet supported on macOS 27).
- `efisync check` tracks new `nullmoth/liberator` releases automatically. Liberator installs macOS 27 onto separate side-by-side APFS volumes without modifying your working macOS 26 installation.

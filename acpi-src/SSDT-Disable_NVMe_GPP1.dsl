/*
 * SSDT-Disable_NVMe_GPP1.dsl
 * Hides NVMe Slot 1 (\_SB.PCI0.GPP1, e.g. Samsung PM981/PM981a or SK hynix PC611)
 * from macOS while keeping it visible to Linux and Windows.
 * Enable via `efisync build --disable-nvme-gpp1` if the drive in GPP1 panics macOS.
 */
DefinitionBlock ("", "SSDT", 2, "LEGION", "NoPM981", 0x00001000)
{
    External (_SB_.PCI0.GPP1, DeviceObj)
    External (_SB_.PCI0.GPP1.DEV0, DeviceObj)

    Scope (\_SB.PCI0.GPP1.DEV0)
    {
        Method (_STA, 0, NotSerialized)
        {
            If (_OSI ("Darwin"))
            {
                Return (Zero)
            }
            Return (0x0F)
        }
    }
}

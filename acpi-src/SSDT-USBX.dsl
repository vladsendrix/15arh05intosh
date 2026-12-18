/*
 * SSDT-USBX.dsl & SSDT-ALS0.dsl reference stubs for Lenovo Legion 5 15ARH05.
 * Production binary AML tables in EFI/OC/ACPI/ are verified 15ARH05 tables.
 */
DefinitionBlock ("", "SSDT", 2, "LEGION", "USBX", 0x00001000)
{
    Scope (\_SB)
    {
        Device (USBX)
        {
            Name (_ADR, Zero)
            Method (_DSM, 4, NotSerialized)
            {
                If (!Arg2) { Return (Buffer (One) { 0x03 }) }
                Return (Package (0x08)
                {
                    "kUSBSleepPowerSupply", 0x13EC,
                    "kUSBSleepPortCurrentLimit", 0x0834,
                    "kUSBWakePowerSupply", 0x13EC,
                    "kUSBWakePortCurrentLimit", 0x0834
                })
            }
        }
    }
}

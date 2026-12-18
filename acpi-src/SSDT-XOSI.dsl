/*
 * SSDT-XOSI.dsl
 * Emulates Windows 2015 ACPI OS version for Darwin so Synaptics I2C touchpad
 * (\_SB.I2CD.TPDD) and related Lenovo ACPI paths initialize properly.
 * Requires ACPI Patch: _OSI -> XOSI.
 */
DefinitionBlock ("", "SSDT", 2, "LEGION", "XOSI", 0x00001000)
{
    Method (XOSI, 1, NotSerialized)
    {
        If (_OSI ("Darwin"))
        {
            If ((Arg0 == "Windows 2015"))
            {
                Return (Ones)
            }
            Return (Zero)
        }
        Return (_OSI (Arg0))
    }
}

/*
 * SSDT-PNLF.dsl
 * Backlight device for AMD Vega iGPU (`igpu` profile with NootedRed).
 * Disabled in `nvidia` profile where NullMoth NVRMFB manages backlight directly.
 */
DefinitionBlock ("", "SSDT", 2, "LEGION", "PNLF", 0x00001000)
{
    Scope (\_SB)
    {
        Device (PNLF)
        {
            Name (_ADR, Zero)
            Name (_HID, EisaId ("APP0002"))
            Name (_CID, "backlight")
            Name (_UID, 0x13)
            Method (_STA, 0, NotSerialized)
            {
                If (_OSI ("Darwin"))
                {
                    Return (0x0B)
                }
                Return (Zero)
            }
        }
    }
}

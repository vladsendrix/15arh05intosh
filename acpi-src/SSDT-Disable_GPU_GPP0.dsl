/*
 * SSDT-Disable_GPU_GPP0.dsl
 * Disables NVIDIA GTX 1650 Mobile (\_SB.PCI0.GPP0.PEGP) under macOS (_OSI("Darwin")).
 * Enabled ONLY in the `igpu` profile; disabled in `nvidia` and `install` profiles.
 */
DefinitionBlock ("", "SSDT", 2, "LEGION", "NoDGPU", 0x00001000)
{
    External (_SB_.PCI0.GPP0, DeviceObj)
    External (_SB_.PCI0.GPP0.PEGP, DeviceObj)
    External (_SB_.PCI0.GPP0.PEGP._OFF, MethodObj)

    Scope (\_SB.PCI0.GPP0.PEGP)
    {
        Method (_INI, 0, NotSerialized)
        {
            If (_OSI ("Darwin"))
            {
                If (CondRefOf (\_SB.PCI0.GPP0.PEGP._OFF))
                {
                    \_SB.PCI0.GPP0.PEGP._OFF ()
                }
            }
        }
    }
}

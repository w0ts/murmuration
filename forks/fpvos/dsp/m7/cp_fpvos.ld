/*
 * cp_fpvos.ld — Standalone Sparrow2 CP (416 MHz Cortex-M7) MRC/IRC coprocessor linker script.
 *
 * Verified Goggles 3 CP memory map:
 *   - Local ITCM: 0x00000000 (staged by LK at global 0x70000000, max 440 KiB)
 *   - Local DTCM: 0x20000000 (visible from AP at global 0x70200000, 440 KiB, stack top 0x2006de50)
 *   - 0x20000100..0x20000fff reserved for .cp_ctrl (struct fpvos_cp_ctrl, uncached 0-wait-state DTCM)
 */
ENTRY(Reset_Handler)

MEMORY
{
    ITCM     (rx)  : ORIGIN = 0x00000000, LENGTH = 0x00010000
    RESERVED (rw)  : ORIGIN = 0x20000000, LENGTH = 0x00000100
    CP_CTRL  (rw)  : ORIGIN = 0x20000100, LENGTH = 0x00000f00
    DTCM     (rwx) : ORIGIN = 0x20001000, LENGTH = 0x0006ce50
}

__stack_top = ORIGIN(DTCM) + LENGTH(DTCM);

SECTIONS
{
    .text : ALIGN(128)
    {
        KEEP(*(.isr_vector))
        *(.text.Reset_Handler)
        *(.text .text.*)
        *(.rodata .rodata.*)
        . = ALIGN(4);
    } > ITCM

    .cp_ctrl (NOLOAD) : ALIGN(4)
    {
        KEEP(*(.cp_ctrl))
    } > CP_CTRL

    .bss (NOLOAD) : ALIGN(4)
    {
        __data_load = .;
        __data_start = .;
        __data_end = .;
        __bss_start = .;
        *(.bss .bss.*)
        *(COMMON)
        . = ALIGN(4);
        __bss_end = .;
    } > DTCM

    .data : ALIGN(4)
    {
        *(.data .data.*)
    } > DTCM AT > ITCM
    ASSERT(SIZEOF(.data) == 0, "cp_fpvos must not have non-zero .data; initialize in main()")

    /DISCARD/ :
    {
        *(.ARM.exidx*)
        *(.ARM.extab*)
        *(.comment)
        *(.note*)
    }
}

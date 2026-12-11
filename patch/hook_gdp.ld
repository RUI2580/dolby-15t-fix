ENTRY(hook_epi)
SECTIONS
{
    . = 0x45240;
    .text : { *(.text.hook_epi) *(.text .text.*) *(.rodata .rodata.*) . = ALIGN(4); }
    /DISCARD/ : { *(.comment) *(.note .note.*) *(.eh_frame .eh_frame_hdr) *(.data .data.* .bss .bss.*) }
}

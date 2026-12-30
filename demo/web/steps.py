#!/usr/bin/env python3
"""The simulator's receivers, one step at a time: its loop becomes a function that a page can call. Once, on tree/."""
import pathlib
import sys

file = pathlib.Path(sys.argv[1]) / "mods/home/sim/receivers.c"
text = file.read_text()


def change(old, new):
    global text
    assert text.count(old) == 1, (text.count(old), old)
    text = text.replace(old, new)


if "receivers_step" not in text:
    begin = text.index("int main(int argc, char **argv) {")
    head, main = text[:begin], text[begin:]
    declared, rest = main.split("    const pid_t parent = getppid();\n")
    declared = declared.split("\n", 1)[1]
    statics = "".join("static " + line[4:] + "\n" if line.strip() else "\n" for line in declared.splitlines())
    text = head + statics.replace("static char want[400], levels[400], status[400], boot[64], p[400];", "static char want[400], levels[400], status[400], boot[64];") + "\n" + rest
    now = '    if (argc == 2 && !strcmp(argv[1], "now")) { printf("at=%lld\\n", (long long)tg_dji_now_ms()); return 0; }\n'
    change(now, "")
    change("dji_says(argv[1]);", "dji_says(g_root);")
    change("    if (argc < 3) return 2;\n    g_root = argv[1];\n", "void receivers_begin(const char *root, const char *boot_file);\nvoid receivers_begin(const char *root, const char *boot_file) {\n    char p[400];\n    g_root = root;\n    dji_says(root);     /* a page does not wait 2 s for the first word */\n")
    change("radio_boot_id(argv[2],", "radio_boot_id(boot_file,")
    change("    while (getppid() == parent) {           /* ends with the simulator */\n", "}\n\n/* STEP_MS of it. -1: a lock is somebody else's */\nint receivers_step(void);\nint receivers_step(void) {\n        char p[400];\n")
    change("{ perror(p); return 1; }", "{ perror(p); return -1; }")
    change("        usleep(STEP_MS * 1000);\n    }\n    return 0;\n}", "        return 0;\n}\n\n#ifndef RECEIVERS_IN_STEPS\nint main(int argc, char **argv) {\n    const pid_t parent = getppid();\n" + now + "    if (argc < 3) return 2;\n    receivers_begin(argv[1], argv[2]);\n    while (getppid() == parent) {           /* ends with the simulator */\n        if (receivers_step() < 0) return 1;\n        usleep(STEP_MS * 1000);\n    }\n    return 0;\n}\n#endif")
    text = text.replace("argv[1], RX[i]", "g_root, RX[i]").replace('fpvos/status.new", argv[1])', 'fpvos/status.new", g_root)')
    before, after = text.split("int receivers_step(void) {")
    text = before.replace("argv[1]", "root") + "int receivers_step(void) {" + after
    file.write_text(text)

if "AIR_ALSO" not in text:
    change("    const int mhz = tuned ? 5732 : w->mhz, near = abs(mhz - 5806) <= 1;", "    const int mhz = tuned ? 5732 : w->mhz, near = abs(mhz - 5806) <= 1 || mhz == AIR_ALSO;")
    at = text.index("\n\n", text.rindex("#include")) + 2
    text = text[:at] + "#ifndef AIR_ALSO\n#define AIR_ALSO 5806    /* MHz: a second picture in the air */\n#endif\n\n" + text[at:]
    file.write_text(text)

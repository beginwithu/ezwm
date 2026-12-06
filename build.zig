const std = @import("std");

pub fn build(b: *std.Build) void {
    const target = b.standardTargetOptions(.{});
    const optimize = b.standardOptimizeOption(.{});

    // Generate wlr-layer-shell-unstable-v1-protocol.h via wayland-scanner
    const gen_layer = b.addSystemCommand(&.{
        "wayland-scanner",
        "server-header",
        "/usr/share/wlr-protocols/unstable/wlr-layer-shell-unstable-v1.xml",
    });
    const layer_hdr = gen_layer.addOutputFileArg("wlr-layer-shell-unstable-v1-protocol.h");

    // Translate C headers for wlroots-0.20 + wayland + xkbcommon + libinput + xcb
    const translate_c = b.addTranslateC(.{
        .root_source_file = b.path("src/c.h"),
        .target = target,
        .optimize = optimize,
        .link_libc = true,
    });
    translate_c.defineCMacro("WLR_USE_UNSTABLE", null);
    translate_c.addIncludePath(layer_hdr.dirname());
    translate_c.addSystemIncludePath(.{ .cwd_relative = "/usr/include/wlroots-0.20" });
    translate_c.addSystemIncludePath(.{ .cwd_relative = "/usr/include/pixman-1" });
    translate_c.addSystemIncludePath(.{ .cwd_relative = "/usr/include/libdrm" });
    const c_mod = translate_c.createModule();

    const root_mod = b.createModule(.{
        .root_source_file = b.path("src/main.zig"),
        .target = target,
        .optimize = optimize,
        .link_libc = true,
        .strip = (optimize != .debug),
    });
    root_mod.addImport("c", c_mod);
    root_mod.linkSystemLibrary("wlroots-0.20", .{});
    root_mod.linkSystemLibrary("wayland-server", .{});
    root_mod.linkSystemLibrary("xkbcommon", .{});
    root_mod.linkSystemLibrary("libinput", .{});
    root_mod.linkSystemLibrary("pixman-1", .{});
    root_mod.linkSystemLibrary("xcb", .{});
    root_mod.linkSystemLibrary("xcb-icccm", .{});

    const exe = b.addExecutable(.{
        .name = "ezwm",
        .root_module = root_mod,
    });
    b.installArtifact(exe);

    // Unit tests for pure dwindle layout engine
    const test_mod = b.createModule(.{
        .root_source_file = b.path("src/dwindle.zig"),
        .target = target,
        .optimize = optimize,
    });
    const dwindle_tests = b.addTest(.{ .root_module = test_mod });
    const run_tests = b.addRunArtifact(dwindle_tests);
    const test_step = b.step("test", "Run dwindle layout unit tests");
    test_step.dependOn(&run_tests.step);
}

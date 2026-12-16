fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=assets/naficore.ico");

    // Embed the Windows UAC `requireAdministrator` manifest and Naficore icon in release builds
    // so that `cargo test` (debug profile) can execute unit tests cleanly without UAC elevation.
    if std::env::var("CARGO_CFG_WINDOWS").is_ok()
        && std::env::var("PROFILE").as_deref() == Ok("release")
    {
        let mut res = winres::WindowsResource::new();

        // Cross-compiling i686-pc-windows-gnu from x86_64 host requires 32-bit windres/ar
        let target_arch = std::env::var("CARGO_CFG_TARGET_ARCH").unwrap_or_default();
        let target_env = std::env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default();
        if target_env == "gnu" && target_arch == "x86" {
            res.set_windres_path("i686-w64-mingw32-windres");
            res.set_ar_path("i686-w64-mingw32-ar");
        }

        // Official Naficore icon
        if std::path::Path::new("assets/naficore.ico").exists() {
            res.set_icon("assets/naficore.ico");
        }

        // Universal processorArchitecture="*" valid on both 32-bit and 64-bit Windows
        res.set_manifest(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
  <assemblyIdentity version="1.1.0.0" processorArchitecture="*" name="Naficore.Nafistack.AgentControl" type="win32"/>
  <description>Nafistack Agent Control — All-in-One IT Operations Tool (Administrator)</description>
  <trustInfo xmlns="urn:schemas-microsoft-com:asm.v3">
    <security>
      <requestedPrivileges>
        <requestedExecutionLevel level="requireAdministrator" uiAccess="false"/>
      </requestedPrivileges>
    </security>
  </trustInfo>
  <application xmlns="urn:schemas-microsoft-com:asm.v3">
    <windowsSettings>
      <dpiAware xmlns="http://schemas.microsoft.com/SMI/2005/WindowsSettings">true/pm</dpiAware>
      <dpiAwareness xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">PerMonitorV2, PerMonitor</dpiAwareness>
    </windowsSettings>
  </application>
</assembly>
"#,
        );
        res.set("ProductName", "Nafistack Agent Control");
        res.set(
            "FileDescription",
            "Nafistack ITMS Pro — Portable All-in-One IT Operations Control Tool",
        );
        res.set("CompanyName", "Naficore");
        res.set("LegalCopyright", "Copyright (c) Naficore");
        res.set("ProductVersion", "1.1.0");
        res.set("FileVersion", "1.1.0");

        if let Err(e) = res.compile() {
            panic!("Failed to compile Windows UAC resource manifest: {}", e);
        }

        // On *-pc-windows-gnu, GNU ld may drop unreferenced `.a` archive members
        // from winres (`libresource.a`). Link `resource.o` directly so the icon,
        // UAC manifest, and version resources are guaranteed to be embedded.
        if target_env == "gnu" {
            let out_dir = std::path::PathBuf::from(
                std::env::var("OUT_DIR").expect("OUT_DIR not set"),
            );
            let obj_path = out_dir.join("resource.o");
            if obj_path.exists() {
                println!(
                    "cargo:rustc-link-arg-bin=itms-agent-control={}",
                    obj_path.display()
                );
            }

            // Workaround for multilib w64devkit where 32-bit multilib uses SJLJ in libgcc.a
            // and does not ship a DWARF `libgcc_eh.a`. Since release uses `panic = "abort"`,
            // `_Unwind_Resume` is never entered at runtime and can safely abort.
            if target_arch == "x86" {
                let c_path = out_dir.join("unwind_abort.c");
                let o_path = out_dir.join("unwind_abort.o");
                let eh_stub = out_dir.join("libgcc_eh.a");
                let _ = std::fs::write(
                    &c_path,
                    "#include <stdlib.h>\nvoid _Unwind_Resume(void *exc) { (void)exc; abort(); }\n",
                );
                let gcc_ok = std::process::Command::new("i686-w64-mingw32-gcc")
                    .args([
                        "-O2",
                        "-c",
                        c_path.to_string_lossy().as_ref(),
                        "-o",
                        o_path.to_string_lossy().as_ref(),
                    ])
                    .status()
                    .map(|s| s.success())
                    .unwrap_or(false);
                if gcc_ok {
                    let _ = std::fs::remove_file(&eh_stub);
                    let _ = std::process::Command::new("i686-w64-mingw32-ar")
                        .args([
                            "rcs",
                            eh_stub.to_string_lossy().as_ref(),
                            o_path.to_string_lossy().as_ref(),
                        ])
                        .status();
                }
                if eh_stub.exists() {
                    println!("cargo:rustc-link-search=native={}", out_dir.display());
                }
                println!("cargo:rustc-link-arg-bin=itms-agent-control=-Wl,--start-group");
                println!("cargo:rustc-link-arg-bin=itms-agent-control=-l:libpthread.a");
                println!("cargo:rustc-link-arg-bin=itms-agent-control=-lgcc");
                println!("cargo:rustc-link-arg-bin=itms-agent-control=-lmsvcrt");
                println!("cargo:rustc-link-arg-bin=itms-agent-control=-lmingwex");
                println!("cargo:rustc-link-arg-bin=itms-agent-control=-lkernel32");
                println!("cargo:rustc-link-arg-bin=itms-agent-control=-Wl,--end-group");
            }
        }
    }
}

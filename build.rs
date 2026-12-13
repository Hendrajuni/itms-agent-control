fn main() {
    println!("cargo:rerun-if-changed=build.rs");

    // Embed the Windows UAC `requireAdministrator` manifest in release builds so that
    // `cargo test` (debug profile) can execute unit tests cleanly without UAC elevation.
    if std::env::var("CARGO_CFG_WINDOWS").is_ok()
        && std::env::var("PROFILE").as_deref() == Ok("release")
    {
        let mut res = winres::WindowsResource::new();
        res.set_manifest(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
  <assemblyIdentity version="1.0.0.0" processorArchitecture="amd64" name="ITMS.AgentControl" type="win32"/>
  <description>ITMS Agent Control — All-in-One IT Operations Tool</description>
  <trustInfo xmlns="urn:schemas-microsoft-com:asm.v3">
    <security>
      <requestedPrivileges>
        <requestedExecutionLevel level="requireAdministrator" uiAccess="false"/>
      </requestedPrivileges>
    </security>
  </trustInfo>
</assembly>
"#,
        );
        res.set("ProductName", "ITMS Agent Control");
        res.set(
            "FileDescription",
            "ITMS Endpoint Agent — Portable All-in-One IT Operations Tool",
        );
        res.set("CompanyName", "ITMS Engineering Team");

        if let Err(e) = res.compile() {
            panic!("Failed to compile Windows UAC resource manifest: {}", e);
        }

        // On x86_64-pc-windows-gnu, GNU ld may drop unreferenced `.a` archive members
        // from winres (`libresource.a`). Link `resource.o` directly so the UAC manifest
        // and version resources are guaranteed to be embedded in the final binary.
        if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("gnu") {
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
        }
    }
}

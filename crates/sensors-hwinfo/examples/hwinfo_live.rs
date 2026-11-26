//! Print what HWiNFO gives PanelForge, with the sensor each key came from (feeds `panelforge --detect`):
//! `cargo run -p panelforge-sensors-hwinfo --example hwinfo_live`  (`-- --all` also lists the hwinfo: keys)
//! `-- --dump out.bin` saves the raw shared-memory block (used to make the test fixture).
fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().collect();
    if let Some(i) = args.iter().position(|a| a == "--dump") {
        let blob = panelforge_sensors_hwinfo::read_blob()?.ok_or_else(|| anyhow::anyhow!("HWiNFO shared memory not found"))?;
        std::fs::write(&args[i + 1], &blob)?;
        println!("wrote {} bytes", blob.len());
        return Ok(());
    }
    let all = args.iter().any(|a| a == "--all");
    let mut src = panelforge_sensors_hwinfo::HwinfoSource::new();
    let t = std::time::Instant::now();
    let found = src.detect();
    println!("{} keys in {:?}", found.len(), t.elapsed());
    for f in found.iter().filter(|f| all || !f.key.starts_with("hwinfo:")) {
        let v = f.text.clone().unwrap_or_else(|| format!("{:.2} {}", f.value, f.unit));
        println!("{:<20} {:<36} <- {}", f.key, v, f.origin);
    }
    Ok(())
}

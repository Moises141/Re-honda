//! Re:Honda CLI
//!
//! Open-source Honda/Acura ECU reflash tool.
//! Foundation binary — GUI will come later.

use anyhow::{bail, Context, Result};
use clap::{Parser, Subcommand};
use tracing::info;
use tracing_subscriber::EnvFilter;

#[derive(Parser, Debug)]
#[command(
    name = "re-honda",
    about = "Re:Honda — open-source Honda/Acura ECU reflash tool",
    long_about = "Re:Honda is a free and open-source tool focused on adding reliable \
support for Honda and Acura ECUs that are poorly supported (or unsupported) \
by existing tools.\n\n\
Safety first. Correctness over convenience. Built so anyone can contribute.",
    version,
    propagate_version = true
)]
struct Cli {
    /// Increase log verbosity (-v, -vv, -vvv)
    #[arg(short, long, action = clap::ArgAction::Count, global = true)]
    verbose: u8,

    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand, Debug)]
enum Commands {
    /// Show information about the tool and built-in ECU definitions
    Info,

    /// List installed J2534 PassThru adapters
    Adapters,

    /// List known / built-in ECU definitions
    Ecus {
        /// Show only definitions marked as tested
        #[arg(long)]
        tested_only: bool,
    },

    /// Validate a firmware file without talking to any hardware
    Validate {
        /// Path to the .rwd / .rwd.gz / .bin file
        file: std::path::PathBuf,
    },

    /// Calculate or correct checksum on a binary image
    Checksum {
        /// Path to the .bin (or full ROM dump) file
        file: std::path::PathBuf,

        /// Algorithm to use (default: sh7058_mod256)
        #[arg(long, default_value = "sh7058_mod256")]
        algo: String,

        /// Write the corrected image back to the original file
        #[arg(long)]
        correct: bool,

        /// Write the corrected image to a different file instead of overwriting
        #[arg(long)]
        output: Option<std::path::PathBuf>,

        /// List available checksum algorithms and exit
        #[arg(long)]
        list_algos: bool,
    },

    /// Open a diagnostic session, optionally unlock (seed/key)
    ///
    /// By default runs against the built-in mock ECU (no hardware required).
    /// Use this to exercise session control, tester present, and security access.
    Probe {
        /// ECU address byte (RWD header 2). Default 0x10 → 0x18DA10F1
        #[arg(long, default_value = "0x10")]
        ecu_address: String,

        /// Look up profile by part number prefix (e.g. R40-A170, R42)
        #[arg(long)]
        part: Option<String>,

        /// Attempt security unlock after entering extended session
        #[arg(long)]
        unlock: bool,

        /// Security level: 01 (default, for .rwd) or 41 (full ROM on some ECUs)
        #[arg(long, default_value = "01")]
        level: String,

        /// Seed/key algorithm id (overrides ecu-db profile)
        #[arg(long)]
        algo: Option<String>,

        /// Also request programming session after unlock
        #[arg(long)]
        programming: bool,

        /// Force mock/simulate mode (default when no real adapter is available)
        #[arg(long, default_value_t = true)]
        simulate: bool,

        /// J2534 library, or a SocketCAN interface (`socketcan:can0`, `can0`, `vcan0`)
        #[arg(long)]
        adapter: Option<String>,
    },

    /// Read current ECU flash into a stock .bin backup (before you reflash)
    Backup {
        /// Output path for the raw backup (e.g. stock-R40.bin)
        output: std::path::PathBuf,

        /// ECU address byte (default 0x10)
        #[arg(long, default_value = "0x10")]
        ecu_address: String,

        /// Start address to read (default 0x8000 for SH7058)
        #[arg(long, default_value = "0x8000")]
        address: String,

        /// Size to read (default 0xF8000 for SH7058)
        #[arg(long, default_value = "0xF8000")]
        size: String,

        /// Part number hint for seed/key selection
        #[arg(long)]
        part: Option<String>,

        /// Seed/key algorithm id
        #[arg(long)]
        algo: Option<String>,
    },

    /// Flash firmware (simulate by default; use --dry-run for unlock only)
    Flash {
        /// Path to the firmware file
        file: std::path::PathBuf,

        /// Perform unlock only — never erase or write
        #[arg(long)]
        dry_run: bool,

        /// Force programming voltage on pin 12 (dangerous, off by default)
        #[arg(long)]
        allow_pin12: bool,

        /// Write a stock backup to this path *before* erase
        #[arg(long)]
        backup: Option<std::path::PathBuf>,
    },

    /// Run the built-in self-test / simulator suite
    Selftest {
        /// Optional path to a stock firmware for more thorough tests
        #[arg(long)]
        stock: Option<std::path::PathBuf>,
    },
}

fn init_logging(verbose: u8) {
    let level = match verbose {
        0 => "info",
        1 => "debug",
        _ => "trace",
    };

    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new(level));

    tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_target(false)
        .with_writer(std::io::stderr)
        .init();
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    init_logging(cli.verbose);

    match cli.command {
        Commands::Info => cmd_info(),
        Commands::Adapters => cmd_adapters(),
        Commands::Ecus { tested_only } => cmd_ecus(tested_only),
        Commands::Validate { file } => cmd_validate(&file),
        Commands::Checksum {
            file,
            algo,
            correct,
            output,
            list_algos,
        } => cmd_checksum(&file, &algo, correct, output.as_deref(), list_algos),
        Commands::Probe {
            ecu_address,
            part,
            unlock,
            level,
            algo,
            programming,
            simulate,
            adapter,
        } => cmd_probe(
            &ecu_address,
            part.as_deref(),
            unlock,
            &level,
            algo.as_deref(),
            programming,
            simulate,
            adapter.as_deref(),
        ),
        Commands::Backup {
            output,
            ecu_address,
            address,
            size,
            part,
            algo,
        } => cmd_backup(
            &output,
            &ecu_address,
            &address,
            &size,
            part.as_deref(),
            algo.as_deref(),
        ),
        Commands::Flash {
            file,
            dry_run,
            allow_pin12,
            backup,
        } => cmd_flash(&file, dry_run, allow_pin12, backup.as_deref()),
        Commands::Selftest { stock } => cmd_selftest(stock.as_deref()),
    }
}

// ---------------------------------------------------------------------------
// Commands
// ---------------------------------------------------------------------------

fn cmd_info() -> Result<()> {
    println!("Re:Honda v{}", env!("CARGO_PKG_VERSION"));
    println!();
    println!("Open-source Honda/Acura ECU reflash tool");
    println!("Goal: reliable support for currently unsupported ECUs");
    println!();
    println!("Safety defaults:");
    println!("  • Programming voltage (pin 12)  → OFF");
    println!("  • Minimum battery voltage       → 11.5 V");
    println!("  • Dry-run available             → yes");
    println!();
    println!("Core crates: transport, protocol, flash-engine,");
    println!("             firmware, checksum, ecu-db, diagnostics, simulator");
    println!();
    println!("Try:  re-honda probe --unlock");
    println!("      re-honda validate testdata/37805-R40-A170-M1.rwd.gz");
    Ok(())
}

fn cmd_ecus(tested_only: bool) -> Result<()> {
    use re_honda_ecu_db::builtin_definitions;

    let defs = builtin_definitions();
    let filtered: Vec<_> = if tested_only {
        defs.into_iter().filter(|d| d.tested).collect()
    } else {
        defs
    };

    if filtered.is_empty() {
        println!("No matching ECU definitions found.");
        return Ok(());
    }

    println!("Known ECU definitions ({}):\n", filtered.len());

    for def in &filtered {
        let status = if def.tested { "tested" } else { "untested" };
        println!("  {}  [{}]", def.part_number, status);
        println!("    Gen      : {}", def.generation);
        println!("    Models   : {}", def.models.join("; "));
        println!("    Family   : {:?}", def.family);
        println!("    Unlock   : {:?}", def.unlock_levels);
        println!("    Seed/Key : {}", def.seed_key_algo);
        println!("    ECU addr : 0x{:02X}", def.ecu_address);
        println!(
            "    Memory   : start=0x{:X}  size=0x{:X}",
            def.memory_map.start_address, def.memory_map.size
        );
        println!("    Checksum : {}", def.memory_map.checksum_id);
        if !def.notes.is_empty() {
            println!("    Notes    : {}", def.notes);
        }
        println!();
    }

    Ok(())
}

fn cmd_validate(file: &std::path::Path) -> Result<()> {
    use re_honda_firmware::Firmware;

    info!(path = %file.display(), "validate requested");

    if !file.exists() {
        bail!("file not found: {}", file.display());
    }

    println!("Loading {} ...", file.display());
    let fw = Firmware::load(file).map_err(|e| anyhow::anyhow!("{e}"))?;

    println!();
    println!("  Format       : {:?}", fw.format);
    println!("  Part number  : {}", fw.part_number);
    println!("  Start addr   : 0x{:X}", fw.start_address);
    println!("  Size         : 0x{:X} ({} bytes)", fw.size, fw.size);
    println!("  ECU address  : 0x{:02X}  (CAN 0x18DA{:02X}F1)", fw.ecu_address, fw.ecu_address);
    println!("  CVN          : 0x{:08X}", fw.cvn);
    println!("  Calibrations : {}", fw.calibrations.len());
    for (i, v) in fw.calibrations.iter().enumerate() {
        println!("    [{i}] {v}");
    }
    if let Some(residual) = fw.sh7058_residual() {
        println!("  SH7058 residual : 0x{:02X}", residual);
    }
    println!();

    match fw.validate() {
        Ok(()) => {
            println!("Validation: PASSED");
            println!("{}", fw.summary());
        }
        Err(e) => {
            println!("Validation: FAILED — {e}");
            bail!("firmware validation failed");
        }
    }

    Ok(())
}

fn cmd_checksum(
    file: &std::path::Path,
    algo_id: &str,
    correct: bool,
    output: Option<&std::path::Path>,
    list_algos: bool,
) -> Result<()> {
    use re_honda_checksum::{algorithm_by_id, known_algorithm_ids};

    if list_algos {
        println!("Available checksum algorithms:");
        for id in known_algorithm_ids() {
            if let Some(a) = algorithm_by_id(id) {
                println!("  {id}  —  {}", a.name());
            }
        }
        return Ok(());
    }

    let algo = algorithm_by_id(algo_id)
        .with_context(|| format!("unknown algorithm '{algo_id}' (try --list-algos)"))?;

    if !file.exists() {
        bail!("file not found: {}", file.display());
    }

    let mut data = std::fs::read(file)
        .with_context(|| format!("failed to read {}", file.display()))?;

    println!("File       : {}", file.display());
    println!("Algorithm  : {} ({})", algo.name(), algo.id());
    println!("Size       : {} bytes (0x{:X})", data.len(), data.len());

    if let Some(off) = algo.adjustment_offset() {
        println!("Adjust @   : 0x{off:X}");
    }

    let residual = algo.calculate(&data)?;
    let valid = residual == 0;
    println!(
        "Residual   : 0x{residual:02X}  {}",
        if valid { "✓ VALID" } else { "✗ INVALID" }
    );

    if !correct {
        return Ok(());
    }

    if valid {
        println!("Already correct — nothing to write.");
        return Ok(());
    }

    algo.correct(&mut data)?;
    let out_path = output.unwrap_or(file);
    std::fs::write(out_path, &data)
        .with_context(|| format!("failed to write {}", out_path.display()))?;
    println!("Corrected image written to {}", out_path.display());
    let after = algo.calculate(&data)?;
    println!("New residual: 0x{after:02X}");

    Ok(())
}

fn cmd_adapters() -> Result<()> {
    use re_honda_transport::list_adapters;
    let list = list_adapters();
    if list.is_empty() {
        println!("No J2534 adapters discovered.");
        println!("On Windows, drivers register under PassThruSupport.04.04.");
        println!("You can still pass a full DLL path: --adapter C:\\path\\to\\driver.dll");
        println!("On Linux, SocketCAN is selected with --adapter socketcan:can0 (or vcan0).");
        return Ok(());
    }
    println!("Installed J2534 adapters:\n");
    for a in list {
        println!("  • {}", a.name);
        if !a.vendor.is_empty() {
            println!("      vendor: {}", a.vendor);
        }
        println!("      library: {}", a.path.display());
        println!();
    }
    Ok(())
}

fn cmd_probe(
    ecu_address_str: &str,
    part: Option<&str>,
    do_unlock: bool,
    level_str: &str,
    algo_override: Option<&str>,
    programming: bool,
    simulate: bool,
    adapter: Option<&str>,
) -> Result<()> {
    use re_honda_ecu_db::find_by_part_number;
    use re_honda_protocol::{honda_request_id, honda_response_id, SecurityLevel};
    use re_honda_simulator::{EcuSimulator, SimConfig};
    use re_honda_transport::{
        is_socketcan_spec, CanFilter, CanTransport, ChannelConfig, J2534Transport, SocketCanTransport,
    };

    let mut ecu_address = parse_u8(ecu_address_str)?;
    let mut seed_key_id = algo_override.unwrap_or("honda_algo1").to_string();
    let mut profile_note = String::new();

    if let Some(p) = part {
        let matches = find_by_part_number(p);
        if matches.is_empty() {
            bail!("no ecu-db entry matching part '{p}'");
        }
        let def = &matches[0];
        ecu_address = def.ecu_address;
        if algo_override.is_none() {
            seed_key_id = def.seed_key_algo.clone();
        }
        profile_note = format!("{} ({})", def.part_number, def.notes);
        println!("Profile    : {}", def.part_number);
        println!("  Family   : {:?}", def.family);
        println!("  Seed/Key : {}", def.seed_key_algo);
    }

    let level = match level_str.trim().to_ascii_lowercase().as_str() {
        "01" | "1" | "level01" | "0x01" => SecurityLevel::Level01,
        "41" | "level41" | "0x41" => SecurityLevel::Level41,
        other => bail!("unknown security level '{other}' (use 01 or 41)"),
    };

    let req_id = honda_request_id(ecu_address);
    let resp_id = honda_response_id(ecu_address);
    let live = !simulate;
    let adapter_spec = adapter.unwrap_or("");
    let use_socketcan = live && is_socketcan_spec(adapter_spec);

    println!(
        "Mode       : {}",
        if use_socketcan {
            "LIVE (SocketCAN)"
        } else if live {
            "LIVE (J2534)"
        } else {
            "SIMULATE (EcuSimulator)"
        }
    );
    println!("ECU addr   : 0x{ecu_address:02X}");
    println!("Request ID : 0x{req_id:08X}");
    println!("Response ID: 0x{resp_id:08X}");
    println!("Level      : {level:?}");
    if !profile_note.is_empty() {
        println!("Note       : {profile_note}");
    }
    println!();

    let channel = ChannelConfig {
        baud_rate: 500_000,
        extended_id: true,
        tx_id: Some(req_id),
        rx_id: Some(resp_id),
    };

    if live {
        println!(
            "Adapter    : {}",
            if adapter_spec.is_empty() {
                "(auto)"
            } else {
                adapter_spec
            }
        );
        let response_filter = [CanFilter {
            id: resp_id,
            mask: 0x1FFF_FFFF,
            is_extended: true,
        }];
        println!();
        println!("⚠  LIVE PROBE — session/unlock only. No erase or write.");
        println!();
        if use_socketcan {
            let mut bus = SocketCanTransport::open_spec(adapter_spec)
                .map_err(|e| anyhow::anyhow!("SocketCAN open_spec: {e}"))?;
            println!("Interface  : {}", bus.iface());
            bus.open(&channel)
                .map_err(|e| anyhow::anyhow!("SocketCAN open: {e}"))?;
            let _ = bus.set_filters(&response_filter);
            match bus.read_battery_voltage() {
                Ok(v) => println!("Battery    : {v:.1} V"),
                Err(e) => println!("Battery    : (unavailable: {e})"),
            }
            run_probe_on_bus(
                &mut bus,
                ecu_address,
                do_unlock,
                programming,
                level,
                &seed_key_id,
            )?;
            let _ = bus.close();
        } else {
            let mut bus = J2534Transport::open_adapter(adapter_spec)
                .map_err(|e| anyhow::anyhow!("J2534 open_adapter: {e}"))?;
            if let Some(path) = bus.library_path() {
                println!("Library    : {}", path.display());
            }
            bus.open(&channel)
                .map_err(|e| anyhow::anyhow!("J2534 channel open: {e}"))?;
            let _ = bus.set_filters(&response_filter);
            match bus.read_battery_voltage() {
                Ok(v) => println!("Battery    : {v:.1} V"),
                Err(e) => println!("Battery    : (unavailable: {e})"),
            }
            run_probe_on_bus(
                &mut bus,
                ecu_address,
                do_unlock,
                programming,
                level,
                &seed_key_id,
            )?;
            let _ = bus.close();
        }
        return Ok(());
    }

    let mut sim = EcuSimulator::new(SimConfig {
        ecu_address,
        max_block: 0x0800,
        ..SimConfig::default()
    });
    sim.open(&channel)?;
    let voltage = sim.read_battery_voltage()?;
    println!("Battery    : {voltage:.1} V");
    if voltage < 11.5 {
        println!("  ⚠  below 11.5 V safety threshold");
    } else {
        println!("  ✓  above safety threshold");
    }
    println!();
    run_probe_on_bus(
        &mut sim,
        ecu_address,
        do_unlock,
        programming,
        level,
        &seed_key_id,
    )?;
    println!("Probe complete (simulator state: {:?}).", sim.state());
    Ok(())
}

fn run_probe_on_bus<T: re_honda_transport::CanTransport>(
    bus: &mut T,
    ecu_address: u8,
    do_unlock: bool,
    programming: bool,
    level: re_honda_protocol::SecurityLevel,
    seed_key_id: &str,
) -> Result<()> {
    use re_honda_ecu_db::algorithm_by_id;
    use re_honda_protocol::UdsClient;

    let mut client = UdsClient::for_ecu(bus, ecu_address);

    print!("→ Extended diagnostic session (0x10 0x03) ... ");
    client.enter_extended_session()?;
    println!("OK");

    print!("→ TesterPresent ... ");
    client.tester_present(false)?;
    println!("OK");

    if do_unlock {
        let algo = algorithm_by_id(seed_key_id)
            .with_context(|| format!("unknown seed/key algorithm '{seed_key_id}'"))?;
        println!("→ Security Access ({level:?}) via '{}' ...", algo.name());
        client.unlock(algo.as_ref(), level)?;
        println!("    unlocked OK");
    } else {
        println!("(unlock skipped — pass --unlock to attempt seed/key)");
    }

    if programming {
        print!("→ Programming session (0x10 0x02) ... ");
        client.enter_programming_session()?;
        println!("OK");
    }

    print!("→ Read calibration ID (0x22 F181) ... ");
    match client.read_data_by_identifier(0xF181) {
        Ok(data) => {
            let s = String::from_utf8_lossy(&data);
            println!("OK  data={:02X?}  ascii={s:?}", data);
        }
        Err(e) => println!("skipped ({e})"),
    }

    println!();
    println!("Probe complete.");
    Ok(())
}


fn cmd_backup(
    output: &std::path::Path,
    ecu_address_str: &str,
    address_str: &str,
    size_str: &str,
    part: Option<&str>,
    algo_override: Option<&str>,
) -> Result<()> {
    use re_honda_ecu_db::{algorithm_by_id, find_by_part_number};
    use re_honda_protocol::{SecurityLevel, UdsClient};
    use re_honda_simulator::{EcuSimulator, SimConfig};
    use re_honda_transport::{CanTransport, ChannelConfig};

    let mut ecu_address = parse_u8(ecu_address_str)?;
    let address = parse_u32(address_str)?;
    let size = parse_u32(size_str)?;
    let mut seed_key_id = algo_override.unwrap_or("honda_algo1").to_string();

    if let Some(p) = part {
        let matches = find_by_part_number(p);
        if matches.is_empty() {
            bail!("no ecu-db entry matching part '{p}'");
        }
        let def = &matches[0];
        ecu_address = def.ecu_address;
        if algo_override.is_none() {
            seed_key_id = def.seed_key_algo.clone();
        }
        println!("Profile    : {}", def.part_number);
    }

    // Cap read to available simulated ROM unless user asks for a small region.
    let rom_len = size.min(0x2000).max(0x100) as usize;
    let read_size = size.min(rom_len as u32);

    println!("Mode       : SIMULATE (EcuSimulator)");
    println!("ECU addr   : 0x{ecu_address:02X}");
    println!("Read region: 0x{address:X} + 0x{read_size:X}");
    println!("Output     : {}", output.display());
    println!();

    let mut sim = EcuSimulator::new(SimConfig {
        ecu_address,
        rom_base: address,
        rom: SimConfig::demo_rom(rom_len),
        max_block: 0x0080,
        ..SimConfig::default()
    });
    sim.open(&ChannelConfig::default())?;

    let voltage = sim.read_battery_voltage()?;
    if voltage < 11.5 {
        bail!("battery {voltage:.1} V below 11.5 V safety threshold");
    }
    println!("Battery    : {voltage:.1} V");

    let algo = algorithm_by_id(&seed_key_id)
        .with_context(|| format!("unknown seed/key algorithm '{seed_key_id}'"))?;

    let mut client = UdsClient::for_ecu(&mut sim, ecu_address);
    print!("→ Extended session ... ");
    client.enter_extended_session()?;
    println!("OK");
    print!("→ TesterPresent ... ");
    client.tester_present(false)?;
    println!("OK");
    print!("→ Unlock ({seed_key_id}) ... ");
    client.unlock(algo.as_ref(), SecurityLevel::Level01)?;
    println!("OK");
    print!("→ Programming session ... ");
    client.enter_programming_session()?;
    println!("OK");
    print!("→ Reading memory ... ");
    let data = client.read_memory(address, read_size)?;
    println!("{} bytes", data.len());

    if let Some(parent) = output.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)?;
        }
    }
    std::fs::write(output, &data)
        .with_context(|| format!("failed to write {}", output.display()))?;

    println!();
    println!("Stock backup saved: {}", output.display());
    println!("Simulator: unlocked={} erased={}", sim.is_unlocked(), sim.was_erased());
    Ok(())
}


fn cmd_flash(
    file: &std::path::Path,
    dry_run: bool,
    allow_pin12: bool,
    backup: Option<&std::path::Path>,
) -> Result<()> {
    use re_honda_ecu_db::algorithm_by_id;
    use re_honda_firmware::Firmware;
    use re_honda_flash_engine::{print_progress, FlashOptions, FlashSession};
    use re_honda_protocol::{SecurityLevel, UdsClient};
    use re_honda_simulator::{EcuSimulator, SimConfig};
    use re_honda_transport::{CanTransport, ChannelConfig};

    println!("Mode       : SIMULATE (EcuSimulator)");
    println!("Firmware   : {}", file.display());
    println!("Dry-run    : {dry_run}");
    if let Some(bp) = backup {
        println!("Backup     : {}", bp.display());
    }
    println!();

    let fw = Firmware::load(file).with_context(|| format!("load {}", file.display()))?;
    fw.validate()
        .with_context(|| "firmware validation failed")?;
    println!("{}", fw.summary());
    println!();

    // Keep simulate transfers bounded for responsiveness.
    let mut fw_sim = fw.clone();
    let sim_cap = 0x400usize;
    if !dry_run && fw_sim.data.len() > sim_cap {
        println!(
            "  (simulating first {sim_cap} bytes of {} byte image)",
            fw_sim.data.len()
        );
        fw_sim.data.truncate(sim_cap);
        fw_sim.size = fw_sim.data.len() as u32;
    }

    let mut sim = EcuSimulator::new(SimConfig {
        ecu_address: fw_sim.ecu_address,
        rom_base: fw_sim.start_address,
        rom: SimConfig::demo_rom(fw_sim.size.max(0x100) as usize),
        max_block: 0x0080,
        ..SimConfig::default()
    });
    sim.open(&ChannelConfig::default())?;
    let voltage = sim.read_battery_voltage()?;

    if allow_pin12 {
        println!("  ⚠  --allow-pin12 ignored in simulate mode (still gated in engine).");
    }

    let opts = FlashOptions {
        dry_run,
        allow_programming_voltage: allow_pin12,
        security_level: SecurityLevel::Level01,
        max_block_size: 0x80,
        backup_path: backup.map(|p| p.to_path_buf()),
        backup_address: backup.map(|_| fw_sim.start_address),
        backup_size: backup.map(|_| fw_sim.size),
        ..Default::default()
    };

    let algo = algorithm_by_id("honda_algo1").context("honda_algo1 missing")?;
    let client = UdsClient::for_ecu(&mut sim, fw_sim.ecu_address);
    let mut session = FlashSession::new(client, &fw_sim, opts)
        .with_progress(Box::new(print_progress));

    let result = session.run(algo.as_ref(), voltage);
    let flash_state = session.state();
    drop(session);
    match result {
        Ok(()) => {
            println!();
            println!(
                "Flash finished: {flash_state:?}  sim unlocked={} erased={} received={}",
                sim.is_unlocked(),
                sim.was_erased(),
                sim.received_firmware().len()
            );
            Ok(())
        }
        Err(e) => {
            bail!("flash session failed: {e}");
        }
    }
}


fn cmd_selftest(stock: Option<&std::path::Path>) -> Result<()> {
    info!(?stock, "selftest requested");

    println!("Self-test / simulator suite\n");

    println!("Checksum algorithms");
    {
        use re_honda_checksum::{ChecksumAlgorithm, Sh7058Checksum};

        let algo = Sh7058Checksum;
        println!("  • {} ({})", algo.name(), algo.id());

        let mut data = vec![0x5Au8; Sh7058Checksum::REQUIRED_LEN];
        data[Sh7058Checksum::ADJUST_OFFSET] = 0x00;

        let before = algo.calculate(&data)?;
        assert_ne!(before, 0, "test pre-condition failed");
        println!("    residual before correct : 0x{before:02X}");

        algo.correct(&mut data)?;
        let after = algo.calculate(&data)?;
        assert_eq!(after, 0);
        println!("    residual after correct  : 0x{after:02X}  ✓");

        let byte = data[Sh7058Checksum::ADJUST_OFFSET];
        algo.correct(&mut data)?;
        assert_eq!(data[Sh7058Checksum::ADJUST_OFFSET], byte);
        println!("    idempotent              : ✓");
    }

    println!();
    println!("ECU database");
    {
        let defs = re_honda_ecu_db::builtin_definitions();
        println!("  • {} definition(s) loaded", defs.len());
        for d in &defs {
            println!("    – {}  seed={}  addr=0x{:02X}", d.part_number, d.seed_key_algo, d.ecu_address);
        }
    }

    println!();
    println!("Seed/key algorithms");
    {
        use re_honda_ecu_db::algorithm_by_id;
        use re_honda_protocol::SecurityLevel;
        for id in ["honda_algo1", "honda_level41_civic", "honda_level41_generic"] {
            if let Some(algo) = algorithm_by_id(id) {
                let seed = [0x11u8, 0x22, 0x33, 0x44];
                let level = if id.contains("41") {
                    SecurityLevel::Level41
                } else {
                    SecurityLevel::Level01
                };
                match algo.compute_key(&seed[..if id.contains("41") { 4 } else { 2 }], level) {
                    Ok(key) => println!("  • {id} → key {:02X?}", key),
                    Err(e) => println!("  • {id} → error: {e}"),
                }
            }
        }
    }

    println!();
    println!("Simulator");
    {
        use re_honda_simulator::EcuSimulator;
        use re_honda_transport::{CanTransport, ChannelConfig};
        let mut sim = EcuSimulator::demo(0x10);
        sim.open(&ChannelConfig::default()).expect("sim open");
        println!("  • starts in state: {:?}  ✓", sim.state());
        println!("  • battery: {:.1} V  ✓", sim.read_battery_voltage().unwrap());
    }

    if let Some(path) = stock {
        println!();
        println!("Stock file provided: {}", path.display());
        println!("  (full stock-file tests not yet implemented)");
    }

    println!();
    println!("Basic self-test passed.");
    Ok(())
}

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

fn parse_u8(s: &str) -> Result<u8> {
    let trimmed = s.trim();
    if let Some(hex) = trimmed
        .strip_prefix("0x")
        .or_else(|| trimmed.strip_prefix("0X"))
    {
        u8::from_str_radix(hex, 16).with_context(|| format!("invalid hex u8 '{s}'"))
    } else {
        trimmed
            .parse::<u8>()
            .with_context(|| format!("invalid u8 '{s}'"))
    }
}

fn parse_u32(s: &str) -> Result<u32> {
    let trimmed = s.trim();
    if let Some(hex) = trimmed
        .strip_prefix("0x")
        .or_else(|| trimmed.strip_prefix("0X"))
    {
        u32::from_str_radix(hex, 16).with_context(|| format!("invalid hex u32 '{s}'"))
    } else {
        trimmed
            .parse::<u32>()
            .with_context(|| format!("invalid u32 '{s}'"))
    }
}

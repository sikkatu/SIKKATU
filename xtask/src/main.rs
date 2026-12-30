// SPDX-License-Identifier: AGPL-3.0-or-later
//! `cargo xtask` — build and check commands for the Sikkatu workspace.
//! `cargo xtask --help` lists the commands; each one is a module of the
//! `xtask` library (`schema`, `tablet`, `refs`, `verify_golden`, `ifc_golden`, `export_check`,
//! `cad_record`, `brief`, `plan`, `sketch`, `chat`, `geology`, `pile`, `structure`,
//! `loads`, `solve`, `rafters`, `mep`, `second`, `chain`, `trace`, `smoke`, `operit`).

fn main() {
    let code = run(std::env::args().skip(1).collect());
    std::process::exit(code);
}

fn run(args: Vec<String>) -> i32 {
    let cmd = args.first().map(String::as_str);
    let rest: Vec<String> = args.iter().skip(1).cloned().collect();
    match cmd {
        None | Some("--help") | Some("-h") | Some("help") => {
            print_help();
            0
        }
        Some("schema") => xtask::schema::run(&rest),
        Some("tablet-report") => xtask::tablet::run(&rest),
        Some("refs-check") => xtask::refs::run(&rest),
        Some("verify-golden") => xtask::verify_golden::run(&rest),
        Some("ifc-golden") => xtask::ifc_golden::run(&rest),
        Some("export-check") => xtask::export_check::run(&rest),
        Some("cad-record") => xtask::cad_record::run(&rest),
        Some("brief-golden") => xtask::brief::run(&rest),
        Some("llm-eval") => xtask::brief::eval(&rest),
        Some("back-translate") => xtask::back::run(&rest),
        Some("plan-golden") => xtask::plan::golden(&rest),
        Some("plan-sheet") => xtask::plan::sheet(&rest),
        Some("sketch-golden") => xtask::sketch::golden(&rest),
        Some("chat-golden") => xtask::chat::run(&rest),
        Some("geology-golden") => xtask::geology::run(&rest),
        Some("vendor-check") => xtask::vendor::run(&rest),
        Some("mep-check") => xtask::mep::run(&rest),
        Some("pile-check") => xtask::pile::run(&rest),
        Some("struct-golden") => xtask::structure::run(&rest),
        Some("loads-golden") => xtask::loads::run(&rest),
        Some("solve-golden") => xtask::solve::run(&rest),
        Some("design-golden") => xtask::design::run(&rest),
        Some("verify-mutants") => xtask::mutants::run(&rest),
        Some("rafters-golden") => xtask::rafters::run(&rest),
        Some("second-check") => xtask::second::run(&rest),
        Some("section-check") => xtask::section::run(&rest),
        Some("chain") => xtask::chain::run(&rest),
        Some("trace-golden") => xtask::trace::run(&rest),
        Some("http-smoke") => xtask::smoke::run(&rest),
        Some("operit-pkg") => xtask::operit::run(&rest),
        Some(other) => {
            eprintln!("xtask: unknown command {other:?}");
            print_help();
            2
        }
    }
}

fn print_help() {
    println!("cargo xtask - Sikkatu helper commands");
    println!();
    println!("  schema [--check]         build the files of schema/ from the types of the model");
    println!("  tablet-report --pr N.M   run tablet commands of PR N.M and write the report");
    println!(
        "  refs-check [--pr N.M]    verify the reference sets in tests/refs.tsv against the files"
    );
    println!(
        "  verify-golden [--update] the answers of verify.all on the samples against tests/verify/"
    );
    println!("  ifc-golden [--update]    the IFC files of the samples against tests/ifc/");
    println!(
        "  export-check [--only PART] [--update]\n                           the releases of the samples read back; their drawings against tests/drawing/"
    );
    println!(
        "  cad-record --cadtool PATH --version TEXT\n                           record mesh_report of SikkatuCAD on the samples into tests/cad/"
    );
    println!(
        "  brief-golden [bNN] [--update] [--hand]\n                           the briefs of tests/briefs/ read from their records against bNN.brief.json"
    );
    println!(
        "  llm-eval --config FILE --profile NAME [--runs N] [--compare FILE] [--record]\n                           read the briefs with a live model and measure the answers"
    );
    println!(
        "  back-translate --config FILE --profile NAME --lang zh-CN|th|es-MX [--out FILE]\n                           the texts of a language translated back into Russian by a live model"
    );
    println!(
        "  plan-golden [bNN] [--update]\n                           the plans of b01-b06 (seed 1) against tests/plans/bNN.seed1.json"
    );
    println!(
        "  plan-sheet bNN | --sketch pNN | --candidates FILE [--out FILE]\n                           the variants of a brief, or the plan of a sketch over it, as one DXF"
    );
    println!(
        "  sketch-golden [pNN] [--update]\n                           the plans of p01-p03 from their sketches against tests/sketch/pNN.plan.json; p04, p05 refused"
    );
    println!(
        "  chat-golden [cNN] [--update] [--hand]\n                           the dialogues of tests/chat/ from their records against cNN.transcript.txt and cNN.expected.jsonl"
    );
    println!(
        "  geology-golden [NAME] [--update] [--hand] [--lines NAME]\n                           the reports of tests/geology/pdf/ read from their records against NAME.draft.json"
    );
    println!(
        "  geology-golden --live --config FILE --profile P --pdf PATH [--compare REF]\n                           a report of the owner read by a live model, compared with a transfer"
    );
    println!(
        "  vendor-check [viNN] [--update] [--hand]\n                           the makers' documents of tests/vendor/ read from their records against expected.pack.json and expected.review.json; the packs of tests/vendor/midea/"
    );
    println!(
        "  vendor-check --from DIR [NAME]\n                           the packs of tests/vendor/midea/ made anew from the documents in DIR"
    );
    println!("  vendor-check --ask PDF KIND\n                           the questions about a document, for an answer by hand");
    println!(
        "  vendor-check --live --config FILE --profile P --pdf PATH --kind KIND [--compare PACK]\n                           a document of the owner read by a live model, compared with a pack"
    );
    println!(
        "  mep-check [--only loads|vrf] [--update]\n                           the cooling loads of the houses of tests/mep/loads/ and the air conditioners of those of\n                           tests/mep/vrf/ against what another program has found"
    );
    println!(
        "  pile-check               the capacity of piles against a real report and tests/pile/"
    );
    println!(
        "  struct-golden [--update] the frames of the samples against the ones of their plans"
    );
    println!("  loads-golden [--update]  the loads of the samples for a drawing program against tests/loads/");
    println!("  solve-golden [--update]  the analysis of the samples against tests/solve/");
    println!("  section-check [--update] the strength of sections against tests/section/ and another program");
    println!("  design-golden [--update] the bars of the samples against tests/design/");
    println!("  verify-mutants [--update] [mNN ..]\n                           houses damaged on purpose, and what of it the checks notice");
    println!("  rafters-golden [--update]\n                           the frame of the roof of a sample against tests/rafters/");
    println!(
        "  second-check [NAME...] [--suanpan PATH] [--report DIR] [--record]\n                           houses calculated by sikkatu and by suanPan, and how far apart the two are"
    );
    println!(
        "  chain [NAME...] [--project DIR] [--until STEP] [--report DIR] [--update]\n                           houses from the words of the client to what their piles carry: checks, seconds, memory"
    );
    println!(
        "  trace-golden [--update]  the summary of the trace of tests/trace/ against expected.txt"
    );
    println!(
        "  http-smoke --url URL --token-file FILE [--call JSON]\n                           a running sikkatu serve asked by another HTTP client"
    );
    println!(
        "  operit-pkg [--out DIR] [--program FILE] [--version TEXT]\n                           the package of Operit from the operations: dist/operit/sikkatu.js and sikkatu.toolpkg"
    );
}

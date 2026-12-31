//! Pure ProcessLens glossary terms and case-insensitive filter helper.

/// Single glossary entry matching the v0.1.2 ProcessLens glossary.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GlossaryEntry {
    pub term: &'static str,
    pub definition: &'static str,
}

/// Complete set of 20 ProcessLens v0.1.2 glossary entries.
pub const GLOSSARY_ENTRIES: &[GlossaryEntry] = &[
    GlossaryEntry {
        term: "PID (Process Identifier)",
        definition: "A number Windows assigns to a running process while it exists. After a process exits, Windows can reuse the same PID for a completely different process.",
    },
    GlossaryEntry {
        term: "PPID (Parent PID)",
        definition: "The PID that Windows records as the process’s parent. Because a parent can exit or Windows allows a creator to specify a different parent, ProcessLens checks start times before linking them.",
    },
    GlossaryEntry {
        term: "Process identity (PID + start time)",
        definition: "Combining a PID with its creation timestamp prevents confusing an exited process with a newer process that reused the same PID.",
    },
    GlossaryEntry {
        term: "PID reuse",
        definition: "When a process exits and a later process receives the same PID number. ProcessLens marks the link as Inferred and never draws the newer process as the parent.",
    },
    GlossaryEntry {
        term: "Reported by Windows",
        definition: "Windows reported the parent PID and that parent started before the child in the same snapshot. This is direct OS-reported evidence, though a creator can spoof its parent attribute.",
    },
    GlossaryEntry {
        term: "Inferred",
        definition: "A relationship cannot be confirmed directly — for example, the reported parent exited, its PID was reused, or both processes started too close together to confirm order.",
    },
    GlossaryEntry {
        term: "Not visible",
        definition: "Windows refused access or did not expose the data (for example, access denied, protected process, or missing local certificate cache). It is not the same as zero items.",
    },
    GlossaryEntry {
        term: "None observed",
        definition: "The check succeeded at the shown timestamp and returned zero items. For children, it only covers processes alive since monitoring started.",
    },
    GlossaryEntry {
        term: "Private working set",
        definition: "Physical RAM used exclusively by one process (not shared with other processes). It is a practical estimate of how much memory would be freed if the process closed.",
    },
    GlossaryEntry {
        term: "Working set",
        definition: "Total physical RAM currently mapped to the process, including DLLs and pages shared with other processes.",
    },
    GlossaryEntry {
        term: "Commit size",
        definition: "Virtual memory backed by RAM or the page file that Windows has reserved for the process.",
    },
    GlossaryEntry {
        term: "CPU % (total logical capacity)",
        definition: "Percentage of all logical CPU cores combined. Task Manager’s overall headline figure uses a different counter basis, so numbers may differ slightly.",
    },
    GlossaryEntry {
        term: "Module (DLL)",
        definition: "A library or executable image loaded into a process’s address space. ProcessLens reads this list on demand when you open the Process Graph.",
    },
    GlossaryEntry {
        term: "Network endpoint",
        definition: "A TCP or UDP socket currently owned by a PID according to the system endpoint table. UDP sockets have no remote address or connection state.",
    },
    GlossaryEntry {
        term: "Shared service host (svchost)",
        definition: "A Windows host process that runs one or more background services inside a single PID. Multiple services listed under one process share its memory and CPU.",
    },
    GlossaryEntry {
        term: "Embedded Authenticode signature",
        definition: "A cryptographic signature stored directly inside an executable file. ProcessLens verifies it strictly offline using only locally cached certificates.",
    },
    GlossaryEntry {
        term: "Catalog signature",
        definition: "A signature stored in a separate Windows catalog file rather than inside the executable itself. Catalog signatures are not checked in v0.1.3-beta.2.",
    },
    GlossaryEntry {
        term: "File metadata (CompanyName)",
        definition: "Self-reported version resource text embedded in a file. Anyone can write any company name there, so it is shown separately from verified signatures.",
    },
    GlossaryEntry {
        term: "Protected process",
        definition: "A Windows security boundary (such as antivirus or core OS processes) that blocks inspection of command lines, modules, or memory even for administrators.",
    },
    GlossaryEntry {
        term: "Read-only & offline",
        definition: "ProcessLens never terminates, suspends, injects into, or edits processes, and makes zero network requests during normal operation.",
    },
];

/// Filters [`GLOSSARY_ENTRIES`] case-insensitively across `term` and `definition`.
pub fn filter_glossary(query: &str) -> Vec<&'static GlossaryEntry> {
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return GLOSSARY_ENTRIES.iter().collect();
    }
    GLOSSARY_ENTRIES
        .iter()
        .filter(|entry| {
            entry.term.to_lowercase().contains(&q) || entry.definition.to_lowercase().contains(&q)
        })
        .collect()
}

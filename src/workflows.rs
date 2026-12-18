// SPDX-License-Identifier: GPL-3.0-or-later
//! Local checks that match GitHub's: read the project's own GitHub workflow
//! files and turn them into the commands StowLock runs before pushing, with
//! the same settings. Steps that only GitHub can run (GitHub Actions, system
//! package installs, publishing, secrets, other operating systems, containers)
//! are listed as skipped instead of guessed at.

use std::path::Path;

/// One command to run here, as GitHub would.
#[derive(Debug, Clone, PartialEq)]
pub struct PlanStep {
    pub job: String,
    pub name: String,
    pub run: String,
    pub env: Vec<(String, String)>,
    /// Relative to the project folder.
    pub workdir: Option<String>,
    /// Installs Python packages with pip: run here in StowLock's own
    /// throwaway environment, never system-wide.
    pub python_deps: bool,
    /// Installs Cargo tools (cargo-audit, say): run here into StowLock's own
    /// tools folder, skipping any tool this computer already has.
    pub cargo_tools: bool,
    /// The workflow's own time limit for it (`timeout-minutes`, on the step
    /// or its job), in minutes: used here instead of StowLock's setting.
    pub timeout_mins: Option<u64>,
    /// A whole job that runs in this container image on GitHub: `run` is the
    /// job's steps as one script, run here with podman.
    pub container: Option<String>,
}

/// A step only GitHub can run, and why.
#[derive(Debug, Clone, PartialEq)]
pub struct Skipped {
    pub job: String,
    pub name: String,
    pub why: String,
    /// The command (for "install it yourself" hints), when it's a run step.
    pub run: Option<String>,
    /// How many steps to run here came before it (so a later failure can
    /// tell it may depend on this skipped step).
    pub before: usize,
    /// Part of a job that runs only on GitHub as a whole (another system or
    /// a container): listed, but not counted as a step that could run here.
    pub whole_job: bool,
}

impl Skipped {
    /// A skipped step that installs things the later steps may need.
    pub fn is_install(&self) -> bool {
        self.why.starts_with("installs")
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Plan {
    pub steps: Vec<PlanStep>,
    pub skipped: Vec<Skipped>,
    /// Setup actions GitHub uses that this computer already covers
    /// (checkout, toolchain setup, caches).
    pub provided: usize,
    pub files: Vec<String>,
}

impl Plan {
    /// Steps counted for "Ran 5 of 6 GitHub steps here".
    /// Steps in the jobs that could run here (jobs that run only on GitHub,
    /// like an Arch container, are named separately by `github_only_jobs`).
    pub fn total(&self) -> usize {
        self.steps.len() + self.skipped.iter().filter(|s| !s.whole_job).count()
    }

    /// Jobs that run only on GitHub as a whole, by name.
    pub fn github_only_jobs(&self) -> Vec<String> {
        let mut jobs: Vec<String> = Vec::new();
        for sk in self.skipped.iter().filter(|s| s.whole_job) {
            if !jobs.contains(&sk.job) {
                jobs.push(sk.job.clone());
            }
        }
        jobs
    }
}

/// GitHub Actions whose job this computer already does.
const PROVIDED: &[&str] = &[
    "actions/checkout",
    "dtolnay/rust-toolchain",
    "actions-rs/toolchain",
    "actions-rust-lang/setup-rust-toolchain",
    "swatinem/rust-cache",
    "actions/cache",
    "actions/setup-python",
    "actions/setup-node",
    "actions/setup-go",
    "actions/setup-java",
];

fn s(v: &yaml_serde::Value) -> Option<&str> {
    v.as_str()
}

/// Does this workflow run as a check on ordinary pushes or pull requests?
/// (A `push` limited to tags is a release workflow, not a check.)
fn triggers_on_push(on: &yaml_serde::Value) -> bool {
    let wanted = |k: &str| k == "push" || k == "pull_request";
    match on {
        yaml_serde::Value::String(t) => wanted(t),
        yaml_serde::Value::Sequence(v) => v.iter().filter_map(s).any(wanted),
        yaml_serde::Value::Mapping(m) => m.iter().any(|(k, v)| {
            let Some(k) = s(k) else { return false };
            if k == "pull_request" {
                return true;
            }
            if k != "push" {
                return false;
            }
            match v.as_mapping() {
                Some(filters) => {
                    let keys: Vec<&str> = filters.keys().filter_map(s).collect();
                    !(keys.iter().any(|k| k.starts_with("tags"))
                        && !keys
                            .iter()
                            .any(|k| k.starts_with("branches") || k.starts_with("paths")))
                }
                None => true,
            }
        }),
        _ => false,
    }
}

fn env_of(v: &yaml_serde::Value) -> Vec<(String, String)> {
    let mut out = Vec::new();
    if let Some(m) = v.get("env").and_then(|e| e.as_mapping()) {
        for (k, val) in m {
            let (Some(k), Some(val)) = (
                s(k),
                match val {
                    yaml_serde::Value::String(t) => Some(t.clone()),
                    yaml_serde::Value::Number(n) => Some(n.to_string()),
                    yaml_serde::Value::Bool(b) => Some(b.to_string()),
                    _ => None,
                },
            ) else {
                continue;
            };
            // Values from GitHub (secrets, tokens, contexts) can't exist here.
            if !val.contains("${{") {
                out.push((k.to_string(), val));
            }
        }
    }
    out
}

/// pip installs StowLock can run here in its own environment.
fn pip_words() -> [&'static str; 4] {
    [
        "pip install",
        "pip3 install",
        "-m pip install",
        "pipx install",
    ]
}

/// A step that only installs Python packages with pip (nothing system-wide).
pub fn is_python_install(run: &str) -> bool {
    let r = run.to_ascii_lowercase();
    let mut rest = r.clone();
    for w in pip_words() {
        rest = rest.replace(w, " ");
    }
    pip_words().iter().any(|w| r.contains(w))
        && !r.contains("pipx install")
        && github_only_inner(&rest).is_none()
        && !r.contains("${{")
}

/// Why a `run:` command only works on GitHub, if it doesn't work here.
fn github_only(run: &str) -> Option<&'static str> {
    if is_python_install(run) {
        return None;
    }
    github_only_inner(&run.to_ascii_lowercase())
}

fn github_only_inner(r: &str) -> Option<&'static str> {
    let r = r.to_string();
    // GitHub's own files for passing values between steps don't exist here.
    const GITHUB_FILES: [&str; 5] = [
        "github_path",
        "github_env",
        "github_output",
        "github_step_summary",
        "github_state",
    ];
    if GITHUB_FILES.iter().any(|f| r.contains(f)) {
        return Some("uses GitHub's own variables");
    }
    if r.contains("${{") {
        return Some("uses GitHub's own variables");
    }
    let installs = [
        "sudo ",
        "apt-get",
        "apt install",
        "pacman ",
        "dnf ",
        "yum ",
        "brew ",
        "choco ",
        "snap install",
        "pip install",
        "pip3 install",
        "npm install -g",
        "npm i -g",
        "cargo install",
        "go install",
        "gem install",
        "rustup ",
    ];
    if installs.iter().any(|w| r.contains(w)) {
        return Some("installs system packages (GitHub's machine only)");
    }
    let publishes = [
        "gh release",
        "gh api",
        "git push",
        "ssh ",
        "scp ",
        "npm publish",
        "cargo publish",
        "twine upload",
        "docker push",
        "docker login",
        "aws ",
        "gcloud ",
    ];
    if publishes.iter().any(|w| r.contains(w)) {
        return Some("publishes or uploads (GitHub only)");
    }
    None
}

/// The project has a workflow that runs on version tags and publishes the
/// GitHub release itself (so StowLock should push the tag and let it).
/// Does the project have any GitHub workflow (so a push starts a build)?
pub fn has_workflows(dir: &Path) -> bool {
    std::fs::read_dir(dir.join(".github").join("workflows"))
        .map(|d| {
            d.flatten().any(|e| {
                let n = e.file_name().to_string_lossy().to_ascii_lowercase();
                n.ends_with(".yml") || n.ends_with(".yaml")
            })
        })
        .unwrap_or(false)
}

pub fn publishes_releases(dir: &Path) -> bool {
    const PUBLISHERS: [&str; 6] = [
        "gh release create",
        "softprops/action-gh-release",
        "ncipollo/release-action",
        "actions/create-release",
        "goreleaser",
        "taiki-e/upload-rust-binary-action",
    ];
    let Ok(rd) = std::fs::read_dir(dir.join(".github").join("workflows")) else {
        return false;
    };
    rd.flatten().any(|e| {
        let p = e.path();
        if !matches!(
            p.extension().and_then(|x| x.to_str()),
            Some("yml") | Some("yaml")
        ) {
            return false;
        }
        let Ok(text) = std::fs::read_to_string(&p) else {
            return false;
        };
        let Ok(doc) = yaml_serde::from_str::<yaml_serde::Value>(&text) else {
            return false;
        };
        let on = doc
            .get("on")
            .or_else(|| doc.get(yaml_serde::Value::Bool(true)));
        let on_tags = on
            .and_then(|o| o.get("push"))
            .and_then(|p| p.as_mapping())
            .is_some_and(|m| m.keys().filter_map(s).any(|k| k.starts_with("tags")));
        on_tags && PUBLISHERS.iter().any(|w| text.contains(w))
    })
}

/// Read the project's workflows. None when it has no workflow files.
#[cfg(test)]
pub fn plan(dir: &Path) -> Option<Plan> {
    plan_with(dir, false)
}

/// The plan, with jobs that use a container run here too (`containers`:
/// podman is installed and the setting is on).
pub fn plan_with(dir: &Path, containers: bool) -> Option<Plan> {
    let wf_dir = dir.join(".github").join("workflows");
    let mut files: Vec<_> = std::fs::read_dir(&wf_dir)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            matches!(
                p.extension().and_then(|x| x.to_str()),
                Some("yml") | Some("yaml")
            ) && p.metadata().map(|m| m.len() < 1_000_000).unwrap_or(false)
        })
        .collect();
    files.sort();
    files.truncate(20);
    if files.is_empty() {
        return None;
    }
    let mut plan = Plan::default();
    for f in files {
        let name = f
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();
        let Ok(text) = std::fs::read_to_string(&f) else {
            continue;
        };
        let Ok(doc) = yaml_serde::from_str::<yaml_serde::Value>(&text) else {
            plan.skipped.push(Skipped {
                job: name.clone(),
                name: "whole file".into(),
                why: "couldn't be read".into(),
                run: None,
                before: plan.steps.len(),
                whole_job: false,
            });
            continue;
        };
        // YAML reads a bare `on:` key as true.
        let on = doc
            .get("on")
            .or_else(|| doc.get(yaml_serde::Value::Bool(true)));
        if !on.map(triggers_on_push).unwrap_or(false) {
            continue; // releases, schedules and manual runs aren't checks
        }
        plan.files.push(name.clone());
        let wf_env = env_of(&doc);
        let Some(jobs) = doc.get("jobs").and_then(|j| j.as_mapping()) else {
            continue;
        };
        // A matrix job is one job per matrix entry on GitHub, each with its
        // own name (and often its own container image).
        let jobs: Vec<(yaml_serde::Value, yaml_serde::Value, Option<String>)> = jobs
            .iter()
            .flat_map(|(id, job)| expand_matrix(id, job))
            .collect();
        for (job_id, job, again) in &jobs {
            let job_name = job
                .get("name")
                .and_then(s)
                .or_else(|| s(job_id))
                .unwrap_or("job")
                .to_string();
            let job_timeout = minutes(job.get("timeout-minutes"));
            let runs_on = format!("{:?}", job.get("runs-on").cloned().unwrap_or_default())
                .to_ascii_lowercase();
            let steps = job
                .get("steps")
                .and_then(|st| st.as_sequence())
                .cloned()
                .unwrap_or_default();
            let skip_job = |why: &str, plan: &mut Plan| {
                for st in &steps {
                    if st.get("run").is_some() {
                        let n = st
                            .get("name")
                            .and_then(s)
                            .unwrap_or_else(|| st.get("run").and_then(s).unwrap_or("step"));
                        let before = plan.steps.len();
                        plan.skipped.push(Skipped {
                            job: job_name.clone(),
                            name: first_line(n),
                            why: why.to_string(),
                            run: None,
                            before,
                            whole_job: true,
                        });
                    }
                }
            };
            if runs_on.contains("windows") || runs_on.contains("macos") {
                skip_job("runs on Windows or macOS on GitHub", &mut plan);
                continue;
            }
            if let Some(c) = job.get("container") {
                let image = c
                    .as_str()
                    .or_else(|| c.get("image").and_then(s))
                    .unwrap_or("")
                    .to_string();
                if containers && !image.is_empty() && !image.contains("${{") {
                    let mut env = wf_env.clone();
                    env.extend(env_of(job));
                    plan.steps.push(PlanStep {
                        job: job_name.clone(),
                        name: format!("Every step, in a {image} container"),
                        run: container_script(&steps, &mut plan.provided),
                        env,
                        workdir: None,
                        python_deps: false,
                        cargo_tools: false,
                        container: Some(image),
                        timeout_mins: job_timeout,
                    });
                    continue;
                }
                skip_job(
                    "runs in a container on GitHub (Run it here, or Settings › Checks › Container jobs)",
                    &mut plan,
                );
                continue;
            }
            // The same steps with another matrix entry, on this same computer:
            // checked once here (the first entry), the rest on GitHub.
            if let Some(first) = again {
                skip_job(
                    &format!("the same steps as \"{first}\" with other matrix values (checked once here)"),
                    &mut plan,
                );
                continue;
            }
            let job_env = env_of(job);
            let job_wd = job
                .get("defaults")
                .and_then(|d| d.get("run"))
                .and_then(|r| r.get("working-directory"))
                .and_then(s)
                .map(|t| t.to_string());
            for st in &steps {
                if let Some(uses) = st.get("uses").and_then(s) {
                    let base = uses.split('@').next().unwrap_or("").to_ascii_lowercase();
                    if PROVIDED.iter().any(|p| base == *p) {
                        plan.provided += 1;
                    } else {
                        let n = st.get("name").and_then(s).unwrap_or(uses);
                        plan.skipped.push(Skipped {
                            job: job_name.clone(),
                            name: n.to_string(),
                            why: "a GitHub Action (runs only on GitHub)".into(),
                            run: None,
                            before: plan.steps.len(),
                            whole_job: false,
                        });
                    }
                    continue;
                }
                let Some(run) = st.get("run").and_then(s) else {
                    continue;
                };
                let step_name = st
                    .get("name")
                    .and_then(s)
                    .map(|t| t.to_string())
                    .unwrap_or_else(|| first_line(run));
                let step_timeout = minutes(st.get("timeout-minutes")).or(job_timeout);
                let cond = st.get("if").map(|c| format!("{c:?}")).unwrap_or_default();
                let why = if cond.contains("github.") || cond.contains("secrets") {
                    Some("only runs on GitHub in certain cases")
                } else if st
                    .get("shell")
                    .and_then(s)
                    .is_some_and(|sh| sh.contains("pwsh") || sh.contains("powershell"))
                {
                    Some("uses PowerShell")
                } else {
                    github_only(run)
                };
                // A GitHub-only step that installs tools with pip (shellcheck-py,
                // say): install the same packages here, in StowLock's own Python
                // environment, so the checks that need them can run too.
                let mut step_env = wf_env.clone();
                step_env.extend(job_env.clone());
                step_env.extend(env_of(st));
                let convertible =
                    why.filter(|w| !w.starts_with("only runs") && *w != "uses PowerShell");
                // A pinned shellcheck downloaded on GitHub (from its releases,
                // say): the same version here from shellcheck-py, which carries
                // the real program, so a check that insists on its version
                // doesn't find this computer's newer one instead.
                if let Some(v) =
                    convertible.and_then(|_| shellcheck_pin(run, &step_env, &step_name, dir))
                {
                    let pip = format!("pip install \"shellcheck-py~={v}.0\"");
                    if !plan.steps.iter().any(|p| p.run == pip) {
                        plan.steps.push(PlanStep {
                            job: job_name.clone(),
                            name: format!(
                                "shellcheck {v} (here: StowLock's own Python environment)"
                            ),
                            run: pip,
                            python_deps: true,
                            cargo_tools: false,
                            env: step_env.clone(),
                            workdir: None,
                            container: None,
                            timeout_mins: step_timeout,
                        });
                    }
                }
                if let Some(cargo) = convertible.and_then(|_| cargo_lines(run, &step_env)) {
                    if !plan.steps.iter().any(|p| p.run == cargo) {
                        plan.steps.push(PlanStep {
                            job: job_name.clone(),
                            name: format!("{step_name} (here: StowLock's own tools folder)"),
                            run: cargo,
                            python_deps: false,
                            cargo_tools: true,
                            env: step_env.clone(),
                            workdir: None,
                            container: None,
                            timeout_mins: step_timeout,
                        });
                    }
                    if pip_lines(run, &step_env).is_none() {
                        continue;
                    }
                }
                if let Some(pip) = convertible.and_then(|_| pip_lines(run, &step_env)) {
                    let env = step_env.clone();
                    // Anything else the step does (apt-get, say) still only runs on GitHub.
                    let other = run.lines().map(str::trim).any(|l| {
                        !(l.is_empty()
                            || l.starts_with('#')
                            || l.contains("pip install")
                            || l.contains("pip3 install")
                            || l.contains(" -m venv ")
                            || l.contains("cargo install ")
                            || l.to_ascii_lowercase().contains("github_path")
                            || l.starts_with("echo "))
                    });
                    if other {
                        plan.skipped.push(Skipped {
                            job: job_name.clone(),
                            name: step_name.clone(),
                            why: why.unwrap_or_default().into(),
                            run: Some(run.to_string()),
                            before: plan.steps.len(),
                            whole_job: false,
                        });
                    }
                    if !plan.steps.iter().any(|p| p.run == pip) {
                        plan.steps.push(PlanStep {
                            job: job_name.clone(),
                            name: format!("{step_name} (here: StowLock's own Python environment)"),
                            run: pip,
                            python_deps: true,
                            cargo_tools: false,
                            env,
                            workdir: None,
                            container: None,
                            timeout_mins: step_timeout,
                        });
                    }
                    continue;
                }
                if let Some(why) = why {
                    plan.skipped.push(Skipped {
                        job: job_name.clone(),
                        name: step_name,
                        why: why.into(),
                        run: Some(run.to_string()),
                        before: plan.steps.len(),
                        whole_job: false,
                    });
                    continue;
                }
                // The same command in two jobs only needs to run once here.
                if plan.steps.iter().any(|p| p.run.trim() == run.trim()) {
                    continue;
                }
                let mut env = wf_env.clone();
                env.extend(job_env.clone());
                env.extend(env_of(st));
                let workdir = st
                    .get("working-directory")
                    .and_then(s)
                    .map(|t| t.to_string())
                    .or_else(|| job_wd.clone());
                plan.steps.push(PlanStep {
                    job: job_name.clone(),
                    name: step_name,
                    run: run.to_string(),
                    python_deps: is_python_install(run),
                    cargo_tools: false,
                    container: None,
                    timeout_mins: step_timeout,
                    env,
                    workdir,
                });
            }
        }
    }
    if plan.files.is_empty() {
        return None;
    }
    Some(plan)
}

/// The pip installs in a step, rewritten to run in StowLock's own Python
/// environment: "/tmp/tools/bin/pip install shellcheck-py==0.11.0.1" becomes
/// "pip install shellcheck-py==0.11.0.1". None when there are none, or when
/// they depend on GitHub's own values.
/// A `timeout-minutes` value: a number (or a number written as text).
fn minutes(v: Option<&yaml_serde::Value>) -> Option<u64> {
    let v = v?;
    v.as_u64()
        .or_else(|| v.as_f64().map(|f| f.ceil() as u64))
        .or_else(|| v.as_str()?.trim().parse().ok())
        .filter(|m| *m > 0)
}

/// A job as GitHub runs it: once per matrix entry, with `${{ matrix.KEY }}`
/// filled in everywhere. Entries after the first that would run on this
/// same computer (no container image of their own) come with the first
/// one's name, to be listed instead of run again. A job without a matrix (or
/// with one made by an expression) comes back as it is.
fn expand_matrix(
    id: &yaml_serde::Value,
    job: &yaml_serde::Value,
) -> Vec<(yaml_serde::Value, yaml_serde::Value, Option<String>)> {
    use yaml_serde::Value;
    let combos = job
        .get("strategy")
        .and_then(|st| st.get("matrix"))
        .and_then(|m| m.as_mapping())
        .map(matrix_entries)
        .unwrap_or_default();
    if combos.is_empty() {
        return vec![(id.clone(), job.clone(), None)];
    }
    let mut out = Vec::new();
    let mut first_here: Option<String> = None;
    for combo in &combos {
        let j = fill_matrix(job, combo);
        let name = j
            .get("name")
            .and_then(Value::as_str)
            .map(String::from)
            .unwrap_or_else(|| {
                // GitHub names an unnamed matrix job "id (values, ...)".
                let vals: Vec<String> = combo.iter().map(|(_, v)| v.clone()).collect();
                format!("{} ({})", id.as_str().unwrap_or("job"), vals.join(", "))
            });
        let mut j = j;
        if let Some(m) = j.as_mapping_mut() {
            m.insert(Value::String("name".into()), Value::String(name.clone()));
        }
        let own_box = j.get("container").is_some()
            || format!("{:?}", j.get("runs-on").cloned().unwrap_or_default())
                .to_ascii_lowercase()
                .contains("windows")
            || format!("{:?}", j.get("runs-on").cloned().unwrap_or_default())
                .to_ascii_lowercase()
                .contains("macos");
        let again = if own_box {
            None
        } else if let Some(f) = &first_here {
            Some(f.clone())
        } else {
            first_here = Some(name.clone());
            None
        };
        out.push((id.clone(), j, again));
    }
    out
}

/// The matrix's entries: every combination of its lists, with `include`
/// adding to matching entries (or adding entries of its own) and `exclude`
/// taking some away, as GitHub does. Values as text.
fn matrix_entries(m: &yaml_serde::Mapping) -> Vec<Vec<(String, String)>> {
    use yaml_serde::Value;
    let text = |v: &Value| match v {
        Value::String(t) => Some(t.clone()),
        Value::Number(n) => Some(n.to_string()),
        Value::Bool(b) => Some(b.to_string()),
        _ => None,
    };
    let entry = |v: &Value| -> Vec<(String, String)> {
        v.as_mapping()
            .map(|e| {
                e.iter()
                    .filter_map(|(k, v)| Some((k.as_str()?.to_string(), text(v)?)))
                    .collect()
            })
            .unwrap_or_default()
    };
    let mut combos: Vec<Vec<(String, String)>> = vec![Vec::new()];
    let mut axes = false;
    for (k, v) in m {
        let Some(k) = k.as_str() else { continue };
        if k == "include" || k == "exclude" {
            continue;
        }
        let Some(list) = v.as_sequence() else {
            return Vec::new(); // made by an expression: can't be known here
        };
        let vals: Vec<String> = list.iter().filter_map(text).collect();
        axes = true;
        combos = combos
            .iter()
            .flat_map(|c| {
                vals.iter().map(move |v| {
                    let mut c = c.clone();
                    c.push((k.to_string(), v.clone()));
                    c
                })
            })
            .collect();
    }
    if !axes {
        combos.clear();
    }
    let has = |c: &[(String, String)], k: &str, v: &str| c.iter().any(|(a, b)| a == k && b == v);
    if let Some(ex) = m.get("exclude").and_then(Value::as_sequence) {
        for e in ex.iter().map(entry) {
            combos.retain(|c| !e.iter().all(|(k, v)| has(c, k, v)));
        }
    }
    if let Some(inc) = m.get("include").and_then(Value::as_sequence) {
        for e in inc.iter().map(entry) {
            // Adds to every entry it agrees with on the lists' keys.
            let mut matched = false;
            for c in combos.iter_mut() {
                let agrees = e
                    .iter()
                    .all(|(k, v)| !c.iter().any(|(a, _)| a == k) || has(c, k, v));
                let extends = e.iter().any(|(k, _)| !c.iter().any(|(a, _)| a == k));
                if axes && agrees && extends {
                    for (k, v) in &e {
                        if !c.iter().any(|(a, _)| a == k) {
                            c.push((k.clone(), v.clone()));
                        }
                    }
                    matched = true;
                }
            }
            if !matched {
                combos.push(e);
            }
        }
    }
    combos.retain(|c| !c.is_empty());
    combos
}

/// `${{ matrix.KEY }}` filled in throughout a job.
fn fill_matrix(v: &yaml_serde::Value, combo: &[(String, String)]) -> yaml_serde::Value {
    use yaml_serde::Value;
    let re = crate::re!(r"\$\{\{\s*matrix\.([A-Za-z0-9_-]+)\s*\}\}");
    match v {
        Value::String(t) if t.contains("matrix.") => Value::String(
            re.replace_all(t, |c: &regex::Captures| {
                combo
                    .iter()
                    .find(|(k, _)| *k == c[1])
                    .map(|(_, v)| v.clone())
                    .unwrap_or_else(|| c[0].to_string())
            })
            .into_owned(),
        ),
        Value::Sequence(items) => {
            Value::Sequence(items.iter().map(|i| fill_matrix(i, combo)).collect())
        }
        Value::Mapping(m) => Value::Mapping(
            m.iter()
                .map(|(k, val)| (k.clone(), fill_matrix(val, combo)))
                .collect(),
        ),
        other => other.clone(),
    }
}

/// A container job's steps as one script, each in its own subshell (as
/// each GitHub step gets its own shell) and marked, so a failure names its
/// step. GitHub Actions other than the ones this computer covers are left
/// out with a note.
pub fn container_script(steps: &[yaml_serde::Value], provided: &mut usize) -> String {
    let mut out = String::from("set -e\nexport GITHUB_ENV=/tmp/stowlock-github-env GITHUB_PATH=/tmp/stowlock-github-path GITHUB_OUTPUT=/tmp/stowlock-github-output GITHUB_STEP_SUMMARY=/tmp/stowlock-github-summary\n");
    for st in steps {
        if let Some(uses) = st.get("uses").and_then(s) {
            let base = uses.split('@').next().unwrap_or("").to_ascii_lowercase();
            if PROVIDED.iter().any(|p| base == *p) {
                *provided += 1;
            } else {
                out.push_str(&format!(
                    "echo '{CONTAINER_MARK}{} (a GitHub Action: skipped here)'\n",
                    first_line(uses).replace('\'', "")
                ));
            }
            continue;
        }
        let Some(run) = st.get("run").and_then(s) else {
            continue;
        };
        let name = st
            .get("name")
            .and_then(s)
            .map(first_line)
            .unwrap_or_else(|| first_line(run));
        out.push_str(&format!(
            "echo '{CONTAINER_MARK}{}'\n",
            name.replace('\'', "")
        ));
        let cd = st
            .get("working-directory")
            .and_then(s)
            .filter(|w| !w.contains(".."))
            .map(|w| format!("cd '{}'\n", w.replace('\'', "")))
            .unwrap_or_default();
        let mut vars = String::new();
        for (k, v) in env_of(st) {
            vars.push_str(&format!("export {k}='{}'\n", v.replace('\'', "'\\''")));
        }
        out.push_str(&format!("(\n{vars}{cd}{run}\n)\n"));
    }
    out
}

/// The line a container job prints before each step.
pub const CONTAINER_MARK: &str = "::stowlock-step:: ";

/// The step a container job's output stopped in.
pub fn container_step(output: &str) -> Option<String> {
    output
        .lines()
        .rev()
        .find_map(|l| l.trim().strip_prefix(CONTAINER_MARK.trim_end()))
        .map(|n| n.trim().to_string())
}

pub fn pip_lines(run: &str, env: &[(String, String)]) -> Option<String> {
    let mut out = Vec::new();
    for line in run.lines() {
        let filled = fill_env(line.trim(), env);
        let l = filled.as_str();
        if l.starts_with('#') || l.contains("${{") {
            continue;
        }
        let at = ["pip3 install ", "pip install "]
            .iter()
            .filter_map(|w| l.find(w).map(|i| (i, w.len())))
            .min_by_key(|(i, _)| *i);
        let Some((i, n)) = at else { continue };
        let args: Vec<&str> = l[i + n..]
            .split_whitespace()
            .take_while(|a| !matches!(*a, "&&" | "||" | ";" | "|"))
            .filter(|a| !matches!(*a, "--user" | "--break-system-packages"))
            .collect();
        if !args.is_empty() {
            out.push(format!("pip install {}", args.join(" ")));
        }
    }
    (!out.is_empty()).then(|| out.join("\n"))
}

/// The shellcheck version a step installs some other way than pip (from
/// shellcheck's releases, say), if it pins one: written in the step, in a
/// variable it uses (from the workflow or a file it sources, like
/// scripts/tool-versions), or, failing those, in the step's name.
pub fn shellcheck_pin(
    run: &str,
    env: &[(String, String)],
    step_name: &str,
    dir: &Path,
) -> Option<String> {
    let ver = crate::re!(r"(\d+\.\d+\.\d+)");
    let lines: Vec<String> = run
        .lines()
        .map(|l| fill_env(l.trim(), env))
        .filter(|l| !l.starts_with('#'))
        .collect();
    let mentions = |l: &str| l.to_ascii_lowercase().contains("shellcheck");
    // pip installs are handled already (shellcheck-py); this is for the rest.
    if !lines.iter().any(|l| mentions(l)) || lines.iter().any(|l| mentions(l) && l.contains("pip"))
    {
        return None;
    }
    let installs =
        crate::re!(r"(?i)\b(curl|wget|tar|unzip|install|pacman|apt|apt-get|dnf|brew|snap)\b");
    if !lines.iter().any(|l| installs.is_match(l)) {
        return None;
    }
    // Written in a line about shellcheck: "shellcheck-v0.11.0.linux...".
    let literal = crate::re!(r"(?i)shellcheck[^\s]*?v?(\d+\.\d+\.\d+)");
    for l in lines.iter().filter(|l| mentions(l)) {
        if let Some(c) = literal.captures(l) {
            return Some(c[1].to_string());
        }
    }
    // A variable named for it: from the workflow, the step, or a file the
    // step sources ("SHELLCHECK_VERSION=0.11.0").
    let var =
        crate::re!(r#"(?i)^\s*(?:export\s+)?(SHELLCHECK[A-Z0-9_]*)\s*=\s*["']?v?(\d+\.\d+\.\d+)"#);
    for (k, v) in env {
        if k.to_ascii_uppercase().starts_with("SHELLCHECK") {
            if let Some(c) = ver.captures(v) {
                return Some(c[1].to_string());
            }
        }
    }
    let sourced = crate::re!(r#"^(?:\.|source)\s+["']?([^\s"';&|]+)"#);
    for l in &lines {
        if let Some(c) = var.captures(l) {
            return Some(c[2].to_string());
        }
        if let Some(c) = sourced.captures(l) {
            let file = c[1].trim_start_matches("./");
            if file.contains("..") || file.starts_with('/') {
                continue;
            }
            if let Ok(text) = std::fs::read_to_string(dir.join(file)) {
                if let Some(c) = text.lines().find_map(|t| var.captures(t)) {
                    return Some(c[2].to_string());
                }
            }
        }
    }
    // The step's name: "Install check tools (shellcheck 0.11.0, ...)".
    crate::re!(r"(?i)shellcheck\s+v?(\d+\.\d+\.\d+)")
        .captures(step_name)
        .map(|c| c[1].to_string())
}

/// Fill in `${{ env.NAME }}` from the workflow's own values. Anything else in
/// `${{ }}` (secrets, matrix, github.*) is left as it is, so the line is skipped.
pub fn fill_env(line: &str, env: &[(String, String)]) -> String {
    let re = crate::re!(r"\$\{\{\s*env\.([A-Za-z_][A-Za-z0-9_]*)\s*\}\}");
    re.replace_all(line, |c: &regex::Captures| {
        env.iter()
            .find(|(k, _)| k == &c[1])
            .map(|(_, v)| v.clone())
            .unwrap_or_else(|| c[0].to_string())
    })
    .into_owned()
}

/// The `cargo install` lines in a step, rewritten so a tool this computer
/// already has (from pacman, say) isn't built again:
/// "cargo install cargo-audit --locked" becomes
/// "command -v cargo-audit >/dev/null 2>&1 || cargo install cargo-audit --locked".
pub fn cargo_lines(run: &str, env: &[(String, String)]) -> Option<String> {
    let mut out = Vec::new();
    for line in run.lines() {
        let filled = fill_env(line.trim(), env);
        let l = filled.as_str();
        if l.starts_with('#') || l.contains("${{") {
            continue;
        }
        let Some(i) = l.find("cargo install ") else {
            continue;
        };
        let args: Vec<&str> = l[i + 14..]
            .split_whitespace()
            .take_while(|a| !matches!(*a, "&&" | "||" | ";" | "|"))
            .collect();
        // The first argument that isn't an option (or an option's value).
        let mut tool = None;
        let mut skip_next = false;
        for a in &args {
            if skip_next {
                skip_next = false;
                continue;
            }
            if a.starts_with('-') {
                skip_next = matches!(*a, "--version" | "--git" | "--root" | "--features" | "-F");
                continue;
            }
            tool = Some(a.split('@').next().unwrap_or(a));
            break;
        }
        if let Some(t) = tool {
            out.push(format!(
                "command -v {t} >/dev/null 2>&1 || cargo install {}",
                args.join(" ")
            ));
        }
    }
    (!out.is_empty()).then(|| out.join("\n"))
}

fn first_line(t: &str) -> String {
    let l = t.lines().next().unwrap_or("").trim();
    if l.chars().count() > 60 {
        format!("{}…", l.chars().take(60).collect::<String>())
    } else {
        l.to_string()
    }
}

/// Point `./target/…` paths at StowLock's build cache, where cargo builds
/// when re-checks are kept fast.
pub fn use_build_cache(run: &str, cache: &Path) -> String {
    let c = cache.display().to_string();
    let mut out = String::new();
    for (i, part) in run.split("./target/").enumerate() {
        if i > 0 {
            out.push_str(&c);
            out.push('/');
        }
        out.push_str(part);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_workflows_own_time_limit_is_kept() {
        let d = tempfile::tempdir().unwrap();
        let wf = d.path().join(".github/workflows");
        std::fs::create_dir_all(&wf).unwrap();
        std::fs::write(
            wf.join("ci.yml"),
            "on: [push]\njobs:\n  rust:\n    runs-on: ubuntu-latest\n    timeout-minutes: 40\n    steps:\n      - run: sh scripts/check.sh rust\n      - run: sh scripts/check.sh quick\n        timeout-minutes: 5\n  lint:\n    runs-on: ubuntu-latest\n    steps:\n      - run: sh scripts/check.sh shell\n",
        )
        .unwrap();
        let p = plan(d.path()).unwrap();
        let t = |run: &str| {
            p.steps
                .iter()
                .find(|s| s.run.contains(run))
                .unwrap()
                .timeout_mins
        };
        assert_eq!(t("check.sh rust"), Some(40), "the job's");
        assert_eq!(t("check.sh quick"), Some(5), "the step's own");
        assert_eq!(t("check.sh shell"), None, "none set: StowLock's setting");
    }

    #[test]
    fn matrix_jobs_get_their_real_names() {
        let d = tempfile::tempdir().unwrap();
        let wf = d.path().join(".github/workflows");
        std::fs::create_dir_all(&wf).unwrap();
        std::fs::write(
            wf.join("ci.yml"),
            r#"on: [push]
jobs:
  distros:
    name: ${{ matrix.name }}
    runs-on: ubuntu-latest
    container: ${{ matrix.image }}
    strategy:
      matrix:
        include:
          - name: Debian 13
            image: debian:13
          - name: Fedora
            image: fedora:latest
    steps:
      - run: sh scripts/check.sh pipewire
  rust:
    runs-on: ubuntu-latest
    strategy:
      matrix:
        toolchain: [stable, beta]
        exclude:
          - toolchain: nightly
    steps:
      - run: cargo +${{ matrix.toolchain }} test
"#,
        )
        .unwrap();
        let p = plan(d.path()).expect("a plan");
        let only = p.github_only_jobs();
        assert!(
            only.contains(&"Debian 13".to_string()) && only.contains(&"Fedora".to_string()),
            "{only:?}"
        );
        assert!(!only.iter().any(|j| j.contains("${{")), "{only:?}");
        // Run here once (the first entry), with its value filled in.
        assert!(
            p.steps
                .iter()
                .any(|s| s.job == "rust (stable)" && s.run == "cargo +stable test"),
            "{:?}",
            p.steps
        );
        assert!(!p.steps.iter().any(|s| s.job == "rust (beta)"));
        assert!(only.contains(&"rust (beta)".to_string()));
        // With container jobs on: each image its own job.
        let p = plan_with(d.path(), true).unwrap();
        let imgs: Vec<_> = p.steps.iter().filter_map(|s| s.container.clone()).collect();
        assert_eq!(imgs, vec!["debian:13", "fedora:latest"]);
    }

    #[test]
    fn matrix_entries_like_github() {
        let m: yaml_serde::Mapping = yaml_serde::from_str(
            "os: [a, b]\nv: [1, 2]\nexclude:\n  - os: b\n    v: 2\ninclude:\n  - os: a\n    extra: x\n  - os: c\n    v: 9\n",
        )
        .unwrap();
        let e = matrix_entries(&m);
        let show: Vec<String> = e
            .iter()
            .map(|c| {
                c.iter()
                    .map(|(k, v)| format!("{k}={v}"))
                    .collect::<Vec<_>>()
                    .join(",")
            })
            .collect();
        assert_eq!(
            show,
            vec![
                "os=a,v=1,extra=x",
                "os=a,v=2,extra=x",
                "os=b,v=1",
                "os=c,v=9"
            ]
        );
        let expr: yaml_serde::Mapping = yaml_serde::from_str("os: ${{ fromJSON(x) }}\n").unwrap();
        assert!(matrix_entries(&expr).is_empty());
    }

    #[test]
    fn a_pinned_shellcheck_is_found_however_its_written() {
        let d = tempfile::tempdir().unwrap();
        let none: Vec<(String, String)> = Vec::new();
        let pin = |run: &str, env: &[(String, String)], name: &str| {
            shellcheck_pin(run, env, name, d.path())
        };
        // In the download's address.
        let run = "curl -fsSL https://github.com/koalaman/shellcheck/releases/download/v0.11.0/shellcheck-v0.11.0.linux.x86_64.tar.xz | tar -xJ\nsudo cp shellcheck-v0.11.0/shellcheck /usr/local/bin/";
        assert_eq!(pin(run, &none, "Install").as_deref(), Some("0.11.0"));
        // In the workflow's env.
        let env = vec![("SHELLCHECK_VERSION".to_string(), "v0.11.0".to_string())];
        let run = "curl -fsSL \"https://github.com/koalaman/shellcheck/releases/download/${SHELLCHECK_VERSION}/shellcheck-${SHELLCHECK_VERSION}.linux.x86_64.tar.xz\" | tar -xJ";
        assert_eq!(pin(run, &env, "Install").as_deref(), Some("0.11.0"));
        // In a file the step sources.
        std::fs::create_dir_all(d.path().join("scripts")).unwrap();
        std::fs::write(
            d.path().join("scripts/tool-versions"),
            "RUFF=0.9.1\nSHELLCHECK_VERSION=0.11.0\n",
        )
        .unwrap();
        let run = ". scripts/tool-versions\ncurl -fsSL \"$URL/v$SHELLCHECK_VERSION/shellcheck.tar.xz\" | tar -xJ\ncargo install --locked cargo-audit cargo-deny";
        assert_eq!(
            pin(run, &none, "Install check tools").as_deref(),
            Some("0.11.0")
        );
        // Only in the name.
        let run = "sh scripts/install-shellcheck.sh\ncargo install cargo-audit";
        assert_eq!(
            pin(
                run,
                &none,
                "Install check tools (shellcheck 0.11.0, cargo-audit, cargo-deny)"
            )
            .as_deref(),
            Some("0.11.0")
        );
        // Not pinned, not installed, or pip (handled already): nothing.
        assert_eq!(
            pin(
                "sudo apt-get install -y shellcheck",
                &none,
                "Install shellcheck"
            ),
            None
        );
        assert_eq!(pin("shellcheck scripts/*.sh", &none, "Lint 0.11.0"), None);
        assert_eq!(
            pin("pip install shellcheck-py==0.11.0.1", &none, "Install"),
            None
        );
    }

    #[test]
    fn a_downloaded_shellcheck_is_installed_here_at_its_version() {
        let d = tempfile::tempdir().unwrap();
        let wf = d.path().join(".github/workflows");
        std::fs::create_dir_all(&wf).unwrap();
        std::fs::write(
            wf.join("ci.yml"),
            "on: [push]\njobs:\n  test:\n    name: Tests (Ubuntu)\n    runs-on: ubuntu-latest\n    steps:\n      - name: Install check tools (shellcheck 0.11.0, cargo-audit)\n        run: |\n          curl -fsSL https://github.com/koalaman/shellcheck/releases/download/v0.11.0/shellcheck-v0.11.0.linux.x86_64.tar.xz | tar -xJ\n          sudo cp shellcheck-v0.11.0/shellcheck /usr/local/bin/\n          cargo install --locked cargo-audit\n      - run: sh scripts/check.sh\n",
        )
        .unwrap();
        let p = plan(d.path()).expect("a plan");
        let sc = p
            .steps
            .iter()
            .find(|s| s.run.contains("shellcheck-py"))
            .expect("shellcheck installed here");
        assert_eq!(sc.run, "pip install \"shellcheck-py~=0.11.0.0\"");
        assert!(sc.python_deps);
        let at = |f: &dyn Fn(&PlanStep) -> bool| p.steps.iter().position(f).unwrap();
        assert!(
            at(&|s| s.run.contains("shellcheck-py")) < at(&|s| s.run.contains("check.sh")),
            "before the checks"
        );
    }

    fn write(dir: &Path, name: &str, text: &str) {
        let wf = dir.join(".github/workflows");
        std::fs::create_dir_all(&wf).unwrap();
        std::fs::write(wf.join(name), text).unwrap();
    }

    #[test]
    fn reads_stowlocks_own_ci() {
        let d = tempfile::tempdir().unwrap();
        write(
            d.path(),
            "ci.yml",
            include_str!("../.github/workflows/ci.yml"),
        );
        write(
            d.path(),
            "release.yml",
            include_str!("../.github/workflows/release.yml"),
        );
        let p = plan(d.path()).unwrap();
        let runs: Vec<&str> = p.steps.iter().map(|s| s.run.as_str()).collect();
        assert!(runs.contains(&"sh scripts/check.sh test"), "{runs:?}");
        assert!(runs.contains(&"sh scripts/check.sh build"));
        assert!(runs.contains(&"sh scripts/check.sh selftest"));
        assert_eq!(
            runs.iter()
                .filter(|r| **r == "sh scripts/check.sh test")
                .count(),
            1,
            "run once"
        );
        // The Arch job runs in a container: listed, not run.
        assert!(p.skipped.iter().any(|s| s.why.contains("container")));
        // The release workflow only runs for tags: not a check.
        assert_eq!(p.files, ["ci.yml"]);
        assert!(p.provided >= 1, "checkout is provided here");
    }

    #[test]
    fn github_only_steps_are_listed_with_reasons() {
        let d = tempfile::tempdir().unwrap();
        write(
            d.path(),
            "ci.yml",
            r#"
name: CI
on: [push]
env:
  RUSTFLAGS: "-D warnings"
  TOKEN: ${{ secrets.TOKEN }}
jobs:
  test:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@v4
      - uses: some/deploy-action@v1
      - run: sudo apt-get install -y libfoo
      - name: Tests
        run: cargo test
        env:
          RUST_LOG: debug
      - run: echo ${{ github.sha }}
      - run: gh release upload v1 x
      - name: Only on main
        if: github.ref == 'refs/heads/main'
        run: make deploy
  mac:
    runs-on: macos-latest
    steps:
      - run: cargo test --features mac
"#,
        );
        let p = plan(d.path()).unwrap();
        assert_eq!(p.steps.len(), 1);
        let t = &p.steps[0];
        assert_eq!(t.name, "Tests");
        assert!(t.env.contains(&("RUSTFLAGS".into(), "-D warnings".into())));
        assert!(t.env.contains(&("RUST_LOG".into(), "debug".into())));
        assert!(
            !t.env.iter().any(|(k, _)| k == "TOKEN"),
            "secrets never come along"
        );
        let why: Vec<&str> = p.skipped.iter().map(|s| s.why.as_str()).collect();
        for w in [
            "a GitHub Action",
            "installs system packages",
            "GitHub's own variables",
            "publishes",
            "certain cases",
            "Windows or macOS",
        ] {
            assert!(why.iter().any(|x| x.contains(w)), "missing: {w} in {why:?}");
        }
        // The macOS job runs only on GitHub: named, not counted as a step.
        assert_eq!(p.total(), 6);
        assert_eq!(p.github_only_jobs(), ["mac"]);
    }

    #[test]
    fn no_workflows_no_plan() {
        let d = tempfile::tempdir().unwrap();
        assert_eq!(plan(d.path()), None);
        write(
            d.path(),
            "nightly.yml",
            "on:\n  schedule:\n    - cron: '0 0 * * *'\njobs: {}\n",
        );
        assert_eq!(
            plan(d.path()),
            None,
            "only push/pull_request workflows are checks"
        );
    }

    #[test]
    fn target_paths_follow_the_build_cache() {
        let c = Path::new("/cache/builds/demo");
        assert_eq!(
            use_build_cache("./target/release/app --self-test", c),
            "/cache/builds/demo/release/app --self-test"
        );
        assert_eq!(use_build_cache("cargo test", c), "cargo test");
    }

    #[test]
    fn knows_when_a_project_publishes_its_own_releases() {
        assert!(publishes_releases(std::path::Path::new(env!(
            "CARGO_MANIFEST_DIR"
        ))));
        let d = tempfile::tempdir().unwrap();
        let wf = d.path().join(".github/workflows");
        std::fs::create_dir_all(&wf).unwrap();
        std::fs::write(wf.join("ci.yml"), "on: [push]\njobs:\n  t:\n    runs-on: ubuntu-latest\n    steps:\n      - run: gh release create x\n").unwrap();
        assert!(!publishes_releases(d.path()), "not on tags");
        std::fs::write(wf.join("rel.yml"), "on:\n  push:\n    tags: ['v*']\njobs:\n  t:\n    runs-on: ubuntu-latest\n    steps:\n      - uses: softprops/action-gh-release@v2\n").unwrap();
        assert!(publishes_releases(d.path()));
    }

    #[test]
    fn stowlocks_own_ci_runs_the_check_script_here() {
        let plan = plan(std::path::Path::new(env!("CARGO_MANIFEST_DIR"))).unwrap();
        let runs: Vec<&str> = plan.steps.iter().map(|s| s.run.trim()).collect();
        assert_eq!(
            runs,
            [
                "pip install --quiet \"shellcheck-py==$SHELLCHECK_VERSION\"",
                "sh scripts/check.sh fmt",
                "sh scripts/check.sh clippy",
                "sh scripts/check.sh test",
                "sh scripts/check.sh build",
                "sh scripts/check.sh selftest",
                "sh scripts/check.sh shell",
                "sh scripts/check.sh sign",
            ],
            "{plan:#?}"
        );
        // The pinned shellcheck is installed here too, in StowLock's own
        // Python environment, so the shell-script section runs locally.
        assert!(plan.steps[0].python_deps);
        assert!(!plan
            .skipped
            .iter()
            .any(|s| s.job == "Checks (Ubuntu)" && s.name == "Install the pinned shellcheck"));
    }

    #[test]
    fn pip_tool_installs_are_rewritten_for_stowlocks_environment() {
        assert_eq!(
            pip_lines("python3 -m venv /tmp/tools\n/tmp/tools/bin/pip install --quiet \"shellcheck-py==$V\"\necho /tmp/tools/bin >> \"$GITHUB_PATH\"", &[]).as_deref(),
            Some("pip install --quiet \"shellcheck-py==$V\"")
        );
        assert_eq!(pip_lines("sudo apt-get install -y shellcheck", &[]), None);
        assert_eq!(
            pip_lines("pip install --user ruff && ruff --version", &[]).as_deref(),
            Some("pip install ruff")
        );
    }

    #[test]
    fn workflow_env_values_are_filled_in() {
        let env = vec![("SHELLCHECK_VERSION".to_string(), "0.11.0.1".to_string())];
        assert_eq!(
            pip_lines(
                "pip install \"shellcheck-py==${{ env.SHELLCHECK_VERSION }}\"",
                &env
            )
            .as_deref(),
            Some("pip install \"shellcheck-py==0.11.0.1\"")
        );
        // Values from GitHub itself can't be known here: the line is left out.
        assert_eq!(pip_lines("pip install x==${{ matrix.v }}", &env), None);
    }

    #[test]
    fn cargo_tool_installs_skip_tools_you_already_have() {
        assert_eq!(
            cargo_lines("cargo install cargo-audit --locked", &[]).as_deref(),
            Some("command -v cargo-audit >/dev/null 2>&1 || cargo install cargo-audit --locked")
        );
        assert_eq!(
            cargo_lines("cargo install --locked --version 0.18.3 cargo-deny", &[]).as_deref(),
            Some("command -v cargo-deny >/dev/null 2>&1 || cargo install --locked --version 0.18.3 cargo-deny")
        );
        assert_eq!(cargo_lines("cargo build --release", &[]), None);
    }

    #[test]
    fn jobs_that_only_run_on_github_arent_counted_as_steps() {
        let p = plan(std::path::Path::new(env!("CARGO_MANIFEST_DIR"))).unwrap();
        assert!(
            p.github_only_jobs().iter().any(|j| j.contains("Arch")),
            "{:?}",
            p.github_only_jobs()
        );
        let arch_steps = p.skipped.iter().filter(|s| s.whole_job).count();
        assert!(arch_steps > 5);
        assert_eq!(p.total(), p.steps.len() + p.skipped.len() - arch_steps);
    }

    #[test]
    fn a_container_job_runs_here_when_turned_on() {
        let d = tempfile::tempdir().unwrap();
        let wf = d.path().join(".github/workflows");
        std::fs::create_dir_all(&wf).unwrap();
        std::fs::write(
            wf.join("ci.yml"),
            "on: [push]\njobs:\n  arch:\n    name: Tests (Arch)\n    runs-on: ubuntu-latest\n    container: archlinux:latest\n    env:\n      CARGO_TERM_COLOR: always\n    steps:\n      - uses: actions/checkout@v4\n      - uses: some/action@v1\n      - name: Install\n        run: pacman -Syu --noconfirm rust\n      - name: Test\n        working-directory: app\n        run: cargo test\n",
        )
        .unwrap();
        // Off: listed as GitHub-only.
        let off = plan_with(d.path(), false).unwrap();
        assert!(off.steps.is_empty());
        assert!(off
            .skipped
            .iter()
            .all(|s| s.whole_job && s.why.contains("container")));
        // On: one step for the whole job, in the same image.
        let on = plan_with(d.path(), true).unwrap();
        assert_eq!(on.steps.len(), 1);
        let st = &on.steps[0];
        assert_eq!(st.container.as_deref(), Some("archlinux:latest"));
        assert_eq!(st.job, "Tests (Arch)");
        assert!(st
            .env
            .iter()
            .any(|(k, v)| k == "CARGO_TERM_COLOR" && v == "always"));
        assert!(st.run.contains("pacman -Syu --noconfirm rust"));
        assert!(st.run.contains("cd 'app'\ncargo test"));
        assert!(st
            .run
            .contains("some/action@v1 (a GitHub Action: skipped here)"));
        // A failure names the step it stopped in.
        let out =
            format!("{CONTAINER_MARK}Install\nok\n{CONTAINER_MARK}Test\nerror: test failed\n");
        assert_eq!(container_step(&out).as_deref(), Some("Test"));
        // The script itself is valid shell.
        let o = crate::proc::run(
            "sh",
            &["-n", "-c", &st.run],
            &crate::proc::Opts::default_timeout(),
        );
        assert!(o.ok(), "{}", o.combined());
    }
}

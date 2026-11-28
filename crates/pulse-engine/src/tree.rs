//! Process tree: parent/child links checked by creation time, and the plan for ending a whole tree.
//!
//! Windows keeps a process's parent PID after the parent exits, and PIDs are reused, so a recorded parent PID
//! can name an unrelated, newer process. A link is kept only when the parent is in the same snapshot and was
//! created no later than the child; otherwise the process is shown as a root. The same ordering makes cycles
//! impossible.
//!
//! **End tree** (desktop only, after confirmation; see docs/KILL-GUARD.md): every member is assessed by the kill
//! guard on its live instance, and the tree is ended only when every member passes. Members are ended children
//! first, each through the same guarded `execute` that ending one process uses.

use crate::guard;
use crate::model::{ActionAssessment, ActionResult, ProcessRow};
use serde::Serialize;
use std::collections::HashMap;

/// At most this many processes are ended by one request.
pub const MAX_MEMBERS: usize = 256;
const MAX_DEPTH: usize = 64;

/// One process and its verified parent.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TreeLink {
    pub pid: i32,
    /// UTC ticks as a decimal string, as in the contracts.
    pub created: String,
    pub parent_pid: Option<i32>,
    pub parent_created: Option<String>,
}

/// Links for every process in `rows`, given each PID's recorded parent PID.
pub fn links(rows: &[ProcessRow], parents: &HashMap<i32, i32>) -> Vec<TreeLink> {
    let by_pid: HashMap<i32, &ProcessRow> = rows.iter().map(|r| (r.pid, r)).collect();
    rows.iter()
        .map(|r| {
            let parent = parents
                .get(&r.pid)
                .filter(|p| **p != r.pid && **p > 0)
                .and_then(|p| by_pid.get(p))
                .filter(|p| p.created <= r.created);
            TreeLink {
                pid: r.pid,
                created: r.created.to_string(),
                parent_pid: parent.map(|p| p.pid),
                parent_created: parent.map(|p| p.created.to_string()),
            }
        })
        .collect()
}

/// The descendants of `root` (not including it), deepest first, so children always come before their parents.
pub fn descendants(root: &ProcessRow, rows: &[ProcessRow], links: &[TreeLink]) -> Vec<ProcessRow> {
    let mut children: HashMap<(i32, String), Vec<&ProcessRow>> = HashMap::new();
    let by_id: HashMap<(i32, String), &ProcessRow> = rows
        .iter()
        .map(|r| ((r.pid, r.created.to_string()), r))
        .collect();
    for l in links {
        if let (Some(pp), Some(pc)) = (l.parent_pid, &l.parent_created)
            && let Some(child) = by_id.get(&(l.pid, l.created.clone()))
        {
            children.entry((pp, pc.clone())).or_default().push(child);
        }
    }
    let mut out = Vec::new();
    fn walk(
        id: (i32, String),
        depth: usize,
        children: &HashMap<(i32, String), Vec<&ProcessRow>>,
        out: &mut Vec<ProcessRow>,
    ) {
        if depth >= MAX_DEPTH || out.len() > MAX_MEMBERS {
            return;
        }
        for c in children.get(&id).into_iter().flatten() {
            walk((c.pid, c.created.to_string()), depth + 1, children, out);
            out.push((*c).clone());
        }
    }
    walk((root.pid, root.created.to_string()), 0, &children, &mut out);
    out
}

/// What the page shows before asking to end a tree.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TreeAssessment {
    pub root: ActionAssessment,
    /// Members other than the root, children first, each with its own assessment.
    pub members: Vec<TreeMember>,
    /// True only when every member, the root included, may be ended.
    pub allowed: bool,
    /// Plain-language reasons when not allowed.
    pub reasons: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TreeMember {
    pub pid: i32,
    pub created: String,
    pub name: String,
    pub verdict: String,
    pub reasons: Vec<String>,
}

/// Combines the assessments of the root and its descendants (children first).
pub fn assess(
    root: &ProcessRow,
    root_assessment: ActionAssessment,
    members: &[(ProcessRow, ActionAssessment)],
) -> TreeAssessment {
    let mut reasons = Vec::new();
    if members.len() + 1 > MAX_MEMBERS {
        reasons.push(format!(
            "This tree has more than {MAX_MEMBERS} processes; end it from its own tools."
        ));
    }
    if root_assessment.verdict == "blocked" {
        reasons.push(format!(
            "{} (PID {}) is protected: {}",
            root.name,
            root.pid,
            root_assessment.reasons.join("; ")
        ));
    }
    for (p, a) in members {
        if a.verdict == "blocked" {
            reasons.push(format!(
                "{} (PID {}) is protected: {}",
                p.name,
                p.pid,
                a.reasons.join("; ")
            ));
        }
    }
    TreeAssessment {
        allowed: reasons.is_empty(),
        root: root_assessment,
        members: members
            .iter()
            .map(|(p, a)| TreeMember {
                pid: p.pid,
                created: p.created.to_string(),
                name: p.name.clone(),
                verdict: a.verdict.clone(),
                reasons: a.reasons.clone(),
            })
            .collect(),
        reasons,
    }
}

/// Checks before ending a tree: the person confirmed, typed the root's exact name, and every member passed the
/// guard. Returns the processes to end, children first and the root last.
pub fn plan(
    root: &ProcessRow,
    assessment: &TreeAssessment,
    members: &[ProcessRow],
    human_confirmed: bool,
    confirmation_name: Option<&str>,
) -> Result<Vec<ProcessRow>, ActionResult> {
    if let Some(refused) = guard::precheck(root, true, human_confirmed, confirmation_name) {
        return Err(refused);
    }
    if !assessment.allowed {
        return Err(ActionResult::new(
            "refused",
            format!("Nothing was ended. {}", assessment.reasons.join(" ")),
        ));
    }
    let mut order: Vec<ProcessRow> = members.to_vec();
    order.push(root.clone());
    Ok(order)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(pid: i32, created: i64, name: &str) -> ProcessRow {
        ProcessRow {
            pid,
            created,
            name: name.into(),
            path: Some(format!(r"C:\dev\{name}")),
            cpu: None,
            working_set: None,
            private_bytes: None,
            threads: None,
            status: "running".into(),
            read_bytes: None,
            write_bytes: None,
            io_rate: None,
        }
    }

    fn ok(row: &ProcessRow) -> ActionAssessment {
        ActionAssessment {
            pid: row.pid,
            created: row.created,
            verdict: "human_review".into(),
            reasons: vec![guard::REVIEW_REASON.into()],
            graceful_available: false,
            force_available: true,
        }
    }

    fn blocked(row: &ProcessRow, why: &str) -> ActionAssessment {
        ActionAssessment {
            verdict: "blocked".into(),
            reasons: vec![why.into()],
            force_available: false,
            ..ok(row)
        }
    }

    fn sample() -> (Vec<ProcessRow>, HashMap<i32, i32>) {
        // shell(10) -> node(20) -> [esbuild(30), worker(40) -> sub(50)]; 60 claims parent 20 but is older (PID reuse).
        let rows = vec![
            p(10, 100, "pwsh.exe"),
            p(20, 200, "node.exe"),
            p(30, 300, "esbuild.exe"),
            p(40, 310, "worker.exe"),
            p(50, 400, "sub.exe"),
            p(60, 150, "stale.exe"),
            p(70, 500, "orphan.exe"),
        ];
        let parents = HashMap::from([
            (20, 10),
            (30, 20),
            (40, 20),
            (50, 40),
            (60, 20),
            (70, 999),
            (10, 10),
        ]);
        (rows, parents)
    }

    #[test]
    fn links_need_a_live_parent_created_no_later_than_the_child() {
        let (rows, parents) = sample();
        let l = links(&rows, &parents);
        let parent = |pid: i32| l.iter().find(|x| x.pid == pid).unwrap().parent_pid;
        assert_eq!(parent(20), Some(10));
        assert_eq!(parent(50), Some(40));
        assert_eq!(
            parent(60),
            None,
            "a parent created after the child is a reused PID"
        );
        assert_eq!(parent(70), None, "an exited parent leaves a root");
        assert_eq!(parent(10), None, "a process is never its own parent");
        assert_eq!(l[1].parent_created.as_deref(), Some("100"));
    }

    #[test]
    fn descendants_come_children_first() {
        let (rows, parents) = sample();
        let l = links(&rows, &parents);
        let d: Vec<i32> = descendants(&rows[1], &rows, &l)
            .iter()
            .map(|r| r.pid)
            .collect();
        assert_eq!(d.len(), 3);
        let pos = |pid| d.iter().position(|x| *x == pid).unwrap();
        assert!(pos(50) < pos(40), "grandchild before its parent");
        assert!(!d.contains(&60) && !d.contains(&10));
        assert!(descendants(&rows[4], &rows, &l).is_empty());
    }

    #[test]
    fn end_tree_needs_every_member_to_pass_the_guard() {
        let (rows, parents) = sample();
        let l = links(&rows, &parents);
        let root = &rows[1];
        let members = descendants(root, &rows, &l);
        let pairs: Vec<_> = members.iter().map(|m| (m.clone(), ok(m))).collect();
        let a = assess(root, ok(root), &pairs);
        assert!(a.allowed && a.reasons.is_empty());
        assert_eq!(a.members.len(), 3);
        let order = plan(root, &a, &members, true, Some("node.exe")).unwrap();
        assert_eq!(order.last().unwrap().pid, 20, "the root is ended last");
        assert_eq!(order.len(), 4);

        // One protected member blocks the whole tree, and says which and why.
        let mut pairs2 = pairs.clone();
        pairs2[0].1 = blocked(
            &pairs2[0].0,
            "Windows service process; manage it through Services",
        );
        let a2 = assess(root, ok(root), &pairs2);
        assert!(!a2.allowed);
        let r = plan(root, &a2, &members, true, Some("node.exe")).unwrap_err();
        assert_eq!(r.status, "refused");
        assert!(r.message.starts_with("Nothing was ended.") && r.message.contains("Services"));

        // A reused PID in the tree (assessed live) also blocks.
        let mut pairs3 = pairs.clone();
        pairs3[1].1 = blocked(
            &pairs3[1].0,
            "PID now identifies a different process instance",
        );
        assert!(!assess(root, ok(root), &pairs3).allowed);

        // A protected root blocks.
        assert!(
            !assess(
                root,
                blocked(root, "The monitor and system processes are protected"),
                &pairs
            )
            .allowed
        );
    }

    #[test]
    fn end_tree_uses_the_single_process_confirmation_rules() {
        let (rows, parents) = sample();
        let l = links(&rows, &parents);
        let root = &rows[1];
        let members = descendants(root, &rows, &l);
        let pairs: Vec<_> = members.iter().map(|m| (m.clone(), ok(m))).collect();
        let a = assess(root, ok(root), &pairs);
        let typed = plan(root, &a, &members, true, Some("Node.exe")).unwrap_err();
        assert_eq!(
            typed.message,
            "Type the exact process name to confirm force termination"
        );
        let wrong_member = plan(root, &a, &members, true, Some("esbuild.exe")).unwrap_err();
        assert_eq!(
            wrong_member.status, "refused",
            "the root's name, not a member's"
        );
        let unconfirmed = plan(root, &a, &members, false, Some("node.exe")).unwrap_err();
        assert!(
            unconfirmed
                .message
                .contains("Human confirmation is required")
        );
    }

    #[test]
    fn very_large_trees_are_refused() {
        let root = p(1, 1, "make.exe");
        let pairs: Vec<_> = (0..MAX_MEMBERS as i32)
            .map(|i| {
                let m = p(100 + i, 10, "cc.exe");
                let a = ok(&m);
                (m, a)
            })
            .collect();
        assert!(!assess(&root, ok(&root), &pairs).allowed);
    }
}

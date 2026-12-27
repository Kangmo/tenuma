//! Per-thread Linux policy for future allocations, inherited by new workers.
//! Configure before constructing a Store or generating benchmark input.
use std::io;

/// Explicit placement must succeed. Automatic discovery may be unavailable
/// inside a sandbox, in which case the inherited policy remains in effect.
pub fn configure(policy: &str) -> io::Result<String> {
    if policy == "off" {
        return Ok("off (inherited policy)".into());
    }
    match apply(policy) {
        Err(error) if policy == "auto" => {
            Ok(format!("inherited policy (auto unavailable: {error})"))
        }
        result => result,
    }
}

#[cfg(not(target_os = "linux"))]
fn apply(_: &str) -> io::Result<String> {
    Err(io::Error::other("NUMA placement requires Linux"))
}

#[cfg(target_os = "linux")]
use linux::apply;

#[cfg(target_os = "linux")]
mod linux {
    use libc::c_ulong;
    use std::{collections::BTreeSet, fs, io, mem::size_of_val};

    // Linux UAPI <linux/mempolicy.h>.
    const MPOL_BIND: i32 = 2;
    const MPOL_INTERLEAVE: i32 = 3;
    const WORD_BITS: usize = c_ulong::BITS as usize;

    // Only kernel-provided lists are expanded. Never size a mask from a CLI id.
    fn list(text: &str) -> io::Result<BTreeSet<usize>> {
        let parse = |n: &str| n.parse::<usize>().map_err(io::Error::other);
        let mut ids = BTreeSet::new();
        for part in text.trim().split(',').filter(|s| !s.is_empty()) {
            let (lo, hi) = part.split_once('-').unwrap_or((part, part));
            ids.extend(parse(lo)?..=parse(hi)?);
        }
        Ok(ids)
    }

    fn mask(ids: &BTreeSet<usize>) -> io::Result<Vec<c_ulong>> {
        let last = ids
            .last()
            .ok_or_else(|| io::Error::other("empty placement mask"))?;
        let mut words = vec![0; last / WORD_BITS + 1];
        for &id in ids {
            words[id / WORD_BITS] |= 1 << (id % WORD_BITS);
        }
        Ok(words)
    }

    fn affinity(cpus: &[c_ulong]) -> io::Result<()> {
        // SAFETY: the syscall reads precisely the supplied mask's byte length.
        let rc = unsafe {
            libc::syscall(
                libc::SYS_sched_setaffinity,
                0,
                size_of_val(cpus),
                cpus.as_ptr(),
            )
        };
        if rc < 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }

    fn memory(mode: i32, nodes: &BTreeSet<usize>) -> io::Result<()> {
        let words = mask(nodes)?;
        // SAFETY: maxnode is the number of addressable bits in the live slice.
        let rc = unsafe {
            libc::syscall(
                libc::SYS_set_mempolicy,
                mode,
                words.as_ptr(),
                words.len() * WORD_BITS,
            )
        };
        if rc < 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }

    fn inherited_policy() -> io::Result<i32> {
        let mut mode = 0i32;
        // SAFETY: only the mode is requested, with a writable int and no mask.
        let rc = unsafe {
            libc::syscall(
                libc::SYS_get_mempolicy,
                &mut mode,
                0usize,
                0usize,
                0usize,
                0usize,
            )
        };
        if rc < 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(mode)
    }

    pub(super) fn apply(policy: &str) -> io::Result<String> {
        let status = fs::read_to_string("/proc/thread-self/status")?;
        let allowed = |field: &str| {
            let text = status
                .lines()
                .find_map(|s| s.strip_prefix(field))
                .ok_or_else(|| io::Error::other("missing thread placement information"))?;
            list(text)
        };
        let online = list(&fs::read_to_string("/sys/devices/system/node/has_memory")?)?;
        let nodes = &allowed("Mems_allowed_list:")? & &online;
        if policy == "auto" {
            if nodes.len() <= 1 || inherited_policy()? != 0 {
                return Ok(format!("inherited policy, allowed nodes {nodes:?}"));
            }
        }
        if matches!(policy, "auto" | "interleave") {
            memory(MPOL_INTERLEAVE, &nodes)?;
            return Ok(format!("interleave {nodes:?}"));
        }

        let node = policy
            .strip_prefix("node:")
            .and_then(|s| s.parse::<usize>().ok())
            .ok_or_else(|| io::Error::other("expected auto, off, interleave or node:N"))?;
        if !nodes.contains(&node) {
            return Err(io::Error::other(format!(
                "node {node} unavailable, allowed {nodes:?}"
            )));
        }
        let path = format!("/sys/devices/system/node/node{node}/cpulist");
        let original = allowed("Cpus_allowed_list:")?;
        let local = &original & &list(&fs::read_to_string(path)?)?;
        if local.is_empty() {
            return Err(io::Error::other(format!("node {node} has no allowed CPUs")));
        }
        affinity(&mask(&local)?)?;
        if let Err(error) = memory(MPOL_BIND, &BTreeSet::from([node])) {
            affinity(&mask(&original)?)?;
            return Err(error);
        }
        Ok(format!("bind node {node}, {} allowed CPUs", local.len()))
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn sparse_cpuset_and_multiword_masks() {
            let ids = list("0-2,6,65,129-130\n").unwrap();
            let selected = &ids & &list("1,4-7,65,130").unwrap();
            assert_eq!(selected, BTreeSet::from([1, 6, 65, 130]));
            let words = mask(&selected).unwrap();
            for i in 0..words.len() * WORD_BITS {
                assert_eq!(
                    words[i / WORD_BITS] & (1 << (i % WORD_BITS)) != 0,
                    selected.contains(&i)
                );
            }
            assert!(mask(&list("").unwrap()).is_err());
            assert!(list("0-X").is_err());
        }
    }
}

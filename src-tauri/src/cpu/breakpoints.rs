//! Breakpoints with conditions, hit counts and log messages, and the run loops that stop at them.
//! The GUI and the DAP server share this; a plain breakpoint is only an address in a set.

use super::Cpu8086;
use crate::types::{phys_addr, AssemblerResult, CpuStatus, StackTag, StepResult};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Log lines kept until the front end collects them.
const MAX_LOG: usize = 5000;

/// Extra rules of a breakpoint; empty strings mean "none".
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct BreakpointRule {
    /// Stop only when this expression is true.
    pub condition: String,
    /// `5` or `>=5` from the 5th hit on, also `=5`, `>5`, `<5`, `<=5`, `%5` (every 5th).
    /// Only passes where the condition holds are counted.
    pub hits: String,
    /// Log this text instead of stopping; `{AX}` inserts a value.
    pub log: String,
}

impl BreakpointRule {
    pub fn is_plain(&self) -> bool {
        self.condition.trim().is_empty() && self.hits.trim().is_empty() && self.log.is_empty()
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub(super) struct RuleState {
    rule: BreakpointRule,
    count: u64,
}

fn hit_matches(rule: &str, count: u64) -> Result<bool, String> {
    let rule = rule.trim();
    let digits = rule.trim_start_matches(['<', '>', '=', '%']);
    let op = &rule[..rule.len() - digits.len()];
    let err = || format!("Invalid hit count '{rule}'");
    let n: u64 = digits.trim().parse().map_err(|_| err())?;
    Ok(match op {
        "" | ">=" => count >= n,
        ">" => count > n,
        "=" | "==" => count == n,
        "<" => count < n,
        "<=" => count <= n,
        "%" if n > 0 => count % n == 0,
        _ => return Err(err()),
    })
}

/// Splits `a={AX}` into `("a=", Some("AX"))`, ...
fn log_parts(text: &str) -> Result<Vec<(&str, Option<&str>)>, String> {
    let mut out = Vec::new();
    let mut rest = text;
    while let Some(open) = rest.find('{') {
        let close = rest[open..].find('}').ok_or("Missing } in the log message")? + open;
        out.push((&rest[..open], Some(&rest[open + 1..close])));
        rest = &rest[close + 1..];
    }
    out.push((rest, None));
    Ok(out)
}

/// Where a run stops on its own, besides breakpoints and the program's end.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Goal {
    Continue,
    /// One instruction.
    Step,
    /// The instruction after a CALL, INT, LOOP or REP. `depth` counts the calls still open, so
    /// recursion through the same return address does not stop early.
    Next { cs: u16, ip: u16, ss: u16, sp: u16, frame: bool, depth: i32 },
    /// Until the current procedure or interrupt handler returns.
    Out { ret: Option<(u16, u16)>, ss: u16, sp: u16, depth: i32 },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stop {
    /// The step budget ran out; call again with the same goal to go on.
    Budget,
    Goal,
    Breakpoint,
    Watchpoint(usize),
    Condition,
    WaitingKey,
    Halted,
    Error,
}

/// A procedure or interrupt handler that has not returned yet.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CallFrame {
    /// Return address.
    pub cs: u16,
    pub ip: u16,
    pub interrupt: bool,
}

fn not_below(sp: u16, start: u16) -> bool {
    (sp.wrapping_sub(start) as i16) >= 0
}

impl Cpu8086 {
    pub fn has_breakpoint(&self, addr: usize) -> bool {
        self.breakpoints.contains(&addr)
    }

    /// Adds or replaces a breakpoint. Its hit count starts again only when the rule changed.
    pub fn set_breakpoint(&mut self, addr: usize, rule: BreakpointRule) {
        self.breakpoints.insert(addr);
        if rule.is_plain() {
            self.bp_rules.remove(&addr);
        } else if self.bp_rules.get(&addr).is_none_or(|s| s.rule != rule) {
            self.bp_rules.insert(addr, RuleState { rule, count: 0 });
        }
    }

    pub fn remove_breakpoint(&mut self, addr: usize) {
        self.breakpoints.remove(&addr);
        self.bp_rules.remove(&addr);
    }

    /// Keeps only the breakpoints whose address passes.
    pub fn retain_breakpoints(&mut self, keep: impl Fn(usize) -> bool) {
        self.breakpoints.retain(|&a| keep(a));
        self.bp_rules.retain(|&a, _| keep(a));
    }

    /// Error text when a rule cannot work: syntax, unknown names, a bad hit count.
    pub fn check_rule(&self, rule: &BreakpointRule) -> Result<(), String> {
        if !rule.condition.trim().is_empty() {
            self.check_expr(&rule.condition)?;
        }
        if !rule.hits.trim().is_empty() {
            hit_matches(&rule.hits, 1)?;
        }
        for expr in log_parts(&rule.log)?.into_iter().filter_map(|(_, e)| e) {
            self.check_expr(expr)?;
        }
        Ok(())
    }

    pub(super) fn reset_hit_counts(&mut self) {
        for s in self.bp_rules.values_mut() {
            s.count = 0;
        }
        self.bp_log.clear();
        self.bp_error = None;
    }

    /// Log lines written by breakpoints since the last call.
    pub fn take_breakpoint_log(&mut self) -> Vec<String> {
        std::mem::take(&mut self.bp_log)
    }

    /// Why a condition could not be evaluated when a breakpoint stopped the program.
    pub fn take_breakpoint_error(&mut self) -> Option<String> {
        self.bp_error.take()
    }

    /// Whether the program must stop before the instruction at CS:IP. Counts the hit and logs.
    #[inline]
    pub(super) fn breakpoint_stops(&mut self) -> bool {
        !self.breakpoints.is_empty() && self.check_breakpoint(phys_addr(self.regs.cs, self.regs.ip))
    }

    fn check_breakpoint(&mut self, addr: usize) -> bool {
        if !self.breakpoints.contains(&addr) {
            return false;
        }
        let Some(state) = self.bp_rules.get(&addr) else {
            return true;
        };
        let mut error = None;
        if !state.rule.condition.trim().is_empty() {
            match self.evaluate_condition(&state.rule.condition) {
                Ok(true) => {}
                Ok(false) => return false,
                // Stopping shows the mistake; going on would look like a condition that never holds.
                Err(e) => error = Some(format!("{}: {e}", state.rule.condition.trim())),
            }
        }
        let count = state.count + 1;
        let hit = state.rule.hits.trim().is_empty() || hit_matches(&state.rule.hits, count).unwrap_or(true);
        let line = (hit && !state.rule.log.is_empty()).then(|| self.render_log(&state.rule.log));
        if let Some(state) = self.bp_rules.get_mut(&addr) {
            state.count = count;
        }
        if error.is_some() {
            self.bp_error = error;
            return true;
        }
        match line {
            Some(line) => {
                if self.bp_log.len() < MAX_LOG {
                    self.bp_log.push(line);
                }
                false
            }
            None => hit,
        }
    }

    fn render_log(&self, text: &str) -> String {
        let mut out = String::new();
        for (plain, expr) in log_parts(text).unwrap_or_default() {
            out.push_str(plain);
            if let Some(e) = expr {
                out.push_str(&self.describe(e).unwrap_or_else(|m| format!("<{m}>")));
            }
        }
        out
    }

    /// The run loops check breakpoints after each instruction, so one on the very first
    /// instruction is checked here. Does nothing once the program has started.
    pub fn check_entry_breakpoint(&mut self) -> bool {
        self.status == CpuStatus::Ready && self.breakpoint_stops()
    }

    /// Open calls, innermost first. A return address that was overwritten is left out.
    pub fn call_frames(&self) -> Vec<CallFrame> {
        let sp = self.regs.sp;
        let mut open: Vec<_> = self
            .stack_annotations
            .values()
            .filter(|a| a.tag != StackTag::Push && a.sp >= sp)
            .filter_map(|a| {
                let (cs, ip) = a.label.rsplit(' ').next()?.split_once(':')?;
                let (cs, ip) = (u16::from_str_radix(cs, 16).ok()?, u16::from_str_radix(ip, 16).ok()?);
                (self.read_mem16(self.regs.ss, a.sp) == ip)
                    .then_some((a.sp, CallFrame { cs, ip, interrupt: a.tag == StackTag::IntReturn }))
            })
            .collect();
        open.sort_by_key(|&(sp, _)| sp);
        open.into_iter().map(|(_, f)| f).collect()
    }

    /// A run that is cut between two slices leaves the status at `Running`.
    pub fn mark_paused(&mut self) {
        if self.status == CpuStatus::Running {
            self.status = CpuStatus::Paused;
        }
    }

    pub fn has_ended(&self) -> bool {
        matches!(self.status, CpuStatus::Halted | CpuStatus::Error)
    }

    pub fn over_goal(&self) -> Goal {
        let ins = super::disassemble_one(&self.ram, self.regs.cs, self.regs.ip);
        let name = ins.mnemonic.to_ascii_lowercase();
        let text = ins.text.to_ascii_lowercase();
        let rep = name.starts_with("rep")
            || ["rep ", "repe ", "repz ", "repne ", "repnz "].iter().any(|p| text.starts_with(p));
        let frame = ins.is_call || ins.is_int;
        if !(frame || rep || name.starts_with("loop")) {
            return Goal::Step;
        }
        let ip = self.regs.ip.wrapping_add(ins.length as u16);
        Goal::Next { cs: self.regs.cs, ip, ss: self.regs.ss, sp: self.regs.sp, frame, depth: 0 }
    }

    pub fn out_goal(&self) -> Goal {
        let ret = self.call_frames().first().map(|f| (f.cs, f.ip));
        Goal::Out { ret, ss: self.regs.ss, sp: self.regs.sp, depth: 0 }
    }

    /// Whether `goal` is reached after `last`, an instruction that started with `sp_before`.
    fn goal_reached(&self, goal: &mut Goal, last: &StepResult, sp_before: u16) -> bool {
        let r = &self.regs;
        let (calls, rets) = last.executed.as_ref().map_or((false, false), |i| (i.is_call || i.is_int, i.is_ret));
        // An INT handled by the emulated BIOS pushes nothing.
        let step = (calls && !not_below(r.sp, sp_before)) as i32 - rets as i32;
        match goal {
            Goal::Continue => false,
            Goal::Step => true,
            Goal::Next { cs, ip, ss, sp, frame, depth } => {
                *depth += step;
                (r.cs, r.ip) == (*cs, *ip) && (!*frame || *depth <= 0 || (r.ss == *ss && not_below(r.sp, *sp)))
            }
            Goal::Out { ret, ss, sp, depth } => {
                *depth += step;
                // SP above the start means the return address of this frame is gone. A procedure
                // that leaves a result on the stack is recognised by its return address.
                let popped = r.ss == *ss && r.sp != *sp && not_below(r.sp, *sp);
                rets && (popped || (*depth < 0 && *ret == Some((r.cs, r.ip))))
            }
        }
    }

    /// Runs up to `max_steps` instructions towards `goal`. `condition` is the stop condition.
    pub fn run_goal(&mut self, goal: &mut Goal, condition: Option<&str>, max_steps: usize) -> (Stop, StepResult) {
        let start_regs = self.regs;
        let condition = condition.filter(|c| !c.trim().is_empty());
        let mut last = StepResult {
            executed: None,
            status: self.status,
            changed_regs: Vec::new(),
            error: self.error_message.clone(),
            stop_condition_matched: None,
            watchpoint_hit: None,
        };
        let mut ports: Vec<u16> = Vec::new();
        let mut stop = Stop::Budget;
        for _ in 0..max_steps {
            if let Some(s) = ended(self.status) {
                stop = s;
                break;
            }
            let sp = self.regs.sp;
            last = self.step();
            if *goal != Goal::Continue {
                for p in &self.last_step_ports {
                    if !ports.contains(p) {
                        ports.push(*p);
                    }
                }
            }
            if let Some(s) = ended(last.status) {
                stop = s;
                break;
            }
            let reached = self.goal_reached(goal, &last, sp);
            if let Some(addr) = last.watchpoint_hit {
                stop = Stop::Watchpoint(addr);
            } else if self.breakpoint_stops() {
                stop = Stop::Breakpoint;
            } else if reached {
                stop = Stop::Goal;
            } else if condition.is_some_and(|c| self.evaluate_condition(c) == Ok(true)) {
                last.stop_condition_matched = condition.map(String::from);
                stop = Stop::Condition;
            }
            if stop != Stop::Budget {
                self.status = CpuStatus::Paused;
                break;
            }
        }
        if *goal != Goal::Continue {
            ports.sort_unstable();
            self.last_step_ports = ports;
        }
        last.status = self.status;
        last.changed_regs = self.diff_regs(&start_regs);
        (stop, last)
    }
}

fn ended(status: CpuStatus) -> Option<Stop> {
    match status {
        CpuStatus::Halted => Some(Stop::Halted),
        CpuStatus::Error => Some(Stop::Error),
        CpuStatus::WaitingKey => Some(Stop::WaitingKey),
        _ => None,
    }
}

/// Source lines that hold an instruction, with the address of their first one. Data is left out.
pub fn code_lines(asm: &AssemblerResult) -> BTreeMap<usize, usize> {
    let mut lines = BTreeMap::new();
    for e in &asm.listing {
        if e.line > 0 && !e.bytes.is_empty() && !is_data(&e.source) {
            lines.entry(e.line).or_insert(e.phys_addr as usize);
        }
    }
    lines
}

fn is_data(source: &str) -> bool {
    let is_dir = |w: &str| ["DB", "DW", "DD", "DQ", "DT"].iter().any(|d| d.eq_ignore_ascii_case(w));
    let code = source.split(';').next().unwrap_or("");
    code.split(|c: char| c.is_whitespace() || c == ':').filter(|w| !w.is_empty()).take(2).any(is_dir)
}

/// The line a breakpoint asked for on `line` goes to: itself or the next one with an instruction.
pub fn nearest_code_line(lines: &BTreeMap<usize, usize>, line: usize) -> Option<(usize, usize)> {
    lines.range(line..).next().map(|(&l, &a)| (l, a))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::assembler::assemble;

    fn load(src: &str) -> (Cpu8086, BTreeMap<usize, usize>) {
        let asm = assemble(src);
        assert!(asm.ok, "{:?}", asm.errors);
        let mut cpu = Cpu8086::new();
        cpu.load_program(&asm);
        (cpu, code_lines(&asm))
    }

    fn rule(condition: &str, hits: &str, log: &str) -> BreakpointRule {
        BreakpointRule { condition: condition.into(), hits: hits.into(), log: log.into() }
    }

    fn run(cpu: &mut Cpu8086, goal: Goal) -> Stop {
        let mut goal = goal;
        cpu.run_goal(&mut goal, None, 100_000).0
    }

    const LOOP: &str = "org 100h\nmov cx, 10\nl1: inc ax\nloop l1\nhlt\n";

    #[test]
    fn condition_hits_and_log() {
        let (mut cpu, lines) = load(LOOP);
        cpu.set_breakpoint(lines[&4], rule("AX == 4", "", ""));
        assert_eq!(run(&mut cpu, Goal::Continue), Stop::Breakpoint);
        assert_eq!((cpu.regs.ax, cpu.regs.cx), (4, 7));
        assert_eq!(run(&mut cpu, Goal::Continue), Stop::Halted);

        for (hits, stops) in [("3", vec![3, 4, 5]), ("=3", vec![3]), ("%4", vec![4, 8]), (">8", vec![9, 10]), ("<3", vec![1, 2])] {
            cpu.reload();
            cpu.set_breakpoint(lines[&4], rule("", hits, ""));
            for s in &stops {
                assert_eq!(run(&mut cpu, Goal::Continue), Stop::Breakpoint, "{hits}");
                assert_eq!(cpu.regs.ax, *s, "{hits}");
            }
            cpu.remove_breakpoint(lines[&4]);
        }

        cpu.reload();
        cpu.set_breakpoint(lines[&4], rule("AX % 2 == 0", "%2", "ax={AX} cx={CX} {1/0}!"));
        assert_eq!(run(&mut cpu, Goal::Continue), Stop::Halted);
        assert_eq!(
            cpu.take_breakpoint_log(),
            ["ax=0004h (4) cx=0007h (7) <Division by zero>!", "ax=0008h (8) cx=0003h (3) <Division by zero>!"]
        );
        assert!(cpu.take_breakpoint_log().is_empty());
    }

    #[test]
    fn counts_start_again_with_the_program_only() {
        let (mut cpu, lines) = load(LOOP);
        cpu.set_breakpoint(lines[&4], rule("", "=3", ""));
        assert_eq!(run(&mut cpu, Goal::Continue), Stop::Breakpoint);
        cpu.set_breakpoint(lines[&4], rule("", "=3", "")); // the same rule set again
        assert_eq!(run(&mut cpu, Goal::Continue), Stop::Halted);
        cpu.reload();
        assert_eq!(run(&mut cpu, Goal::Continue), Stop::Breakpoint);
        assert_eq!(cpu.regs.ax, 3);
    }

    #[test]
    fn a_broken_condition_stops_and_says_why() {
        let (mut cpu, lines) = load(LOOP);
        cpu.set_breakpoint(lines[&4], rule("5 / BX == 1", "", ""));
        assert_eq!(run(&mut cpu, Goal::Continue), Stop::Breakpoint);
        assert_eq!(cpu.take_breakpoint_error().unwrap(), "5 / BX == 1: Division by zero");
        assert!(cpu.check_rule(&rule("AX ==", "", "")).is_err());
        assert!(cpu.check_rule(&rule("", "%0", "")).is_err());
        assert!(cpu.check_rule(&rule("", "abc", "")).is_err());
        assert!(cpu.check_rule(&rule("", "", "{AX")).is_err());
        assert!(cpu.check_rule(&rule("", "", "{nosuch}")).is_err());
        assert!(cpu.check_rule(&rule("AX == 1", ">= 2", "{AX} ok")).is_ok());
    }

    #[test]
    fn entry_breakpoint_is_checked_once() {
        let (mut cpu, lines) = load(LOOP);
        cpu.set_breakpoint(lines[&2], rule("", "", ""));
        assert!(cpu.check_entry_breakpoint());
        assert_eq!(run(&mut cpu, Goal::Continue), Stop::Halted);
        assert!(!cpu.check_entry_breakpoint());
    }

    const FACT: &str = "org 100h
mov ax, 4
call fact
mov dx, 1
hlt
fact proc
cmp ax, 1
je done
push ax
dec ax
call fact
pop cx
mul cx
done: ret
fact endp
";

    #[test]
    fn step_over_and_out_with_recursion() {
        let (mut cpu, lines) = load(FACT);
        cpu.step();
        // Over the outer call: the recursion inside must not end it.
        let goal = cpu.over_goal();
        assert_eq!(run(&mut cpu, goal), Stop::Goal);
        assert_eq!((cpu.regs.ax, phys_addr(cpu.regs.cs, cpu.regs.ip)), (24, lines[&4]));

        // Over the inner call, which goes through the same return address three times.
        cpu.reload();
        cpu.set_breakpoint(lines[&11], rule("", "=1", ""));
        assert_eq!(run(&mut cpu, Goal::Continue), Stop::Breakpoint);
        let sp = cpu.regs.sp;
        let goal = cpu.over_goal();
        assert_eq!(run(&mut cpu, goal), Stop::Goal);
        assert_eq!((cpu.regs.sp, cpu.regs.ax), (sp, 6));

        // Out of the second level: back in the first, after its call.
        cpu.reload();
        cpu.remove_breakpoint(lines[&11]);
        cpu.set_breakpoint(lines[&7], rule("", "=2", ""));
        assert_eq!(run(&mut cpu, Goal::Continue), Stop::Breakpoint);
        assert_eq!(cpu.call_frames().len(), 2);
        let goal = cpu.out_goal();
        assert_eq!(run(&mut cpu, goal), Stop::Goal);
        assert_eq!((phys_addr(cpu.regs.cs, cpu.regs.ip), cpu.regs.ax), (lines[&12], 6));
        assert_eq!(cpu.call_frames().len(), 1);
        let goal = cpu.out_goal();
        assert_eq!(run(&mut cpu, goal), Stop::Goal);
        assert_eq!((phys_addr(cpu.regs.cs, cpu.regs.ip), cpu.regs.ax), (lines[&4], 24));
    }

    #[test]
    fn step_out_goes_on_in_slices() {
        let (mut cpu, lines) = load(FACT);
        cpu.set_breakpoint(lines[&7], rule("", "=1", ""));
        run(&mut cpu, Goal::Continue);
        let mut goal = cpu.out_goal();
        let mut slices = 0;
        while cpu.run_goal(&mut goal, None, 2).0 == Stop::Budget {
            slices += 1;
        }
        assert!(slices > 5);
        assert_eq!(phys_addr(cpu.regs.cs, cpu.regs.ip), lines[&4]);
    }

    #[test]
    fn step_out_of_an_interrupt_handler_and_around_stack_tricks() {
        // INT 60h handler that calls a procedure, then a procedure that leaves its result pushed.
        let (mut cpu, lines) = load(
            "org 100h
mov ax, 0
mov es, ax
mov word ptr es:[180h], offset isr
mov word ptr es:[182h], cs
int 60h
mov dx, 7
call leaves
pop si
hlt
isr: push bx
call helper
pop bx
iret
helper: nop
ret
leaves: pop bx
push 5
push bx
ret
",
        );
        cpu.set_breakpoint(lines[&15], BreakpointRule::default());
        assert_eq!(run(&mut cpu, Goal::Continue), Stop::Breakpoint);
        assert_eq!(cpu.call_frames().iter().map(|f| f.interrupt).collect::<Vec<_>>(), [false, true]);
        let goal = cpu.out_goal();
        assert_eq!(run(&mut cpu, goal), Stop::Goal);
        assert_eq!(phys_addr(cpu.regs.cs, cpu.regs.ip), lines[&13]);
        let goal = cpu.out_goal();
        assert_eq!(run(&mut cpu, goal), Stop::Goal);
        assert_eq!(phys_addr(cpu.regs.cs, cpu.regs.ip), lines[&7]);

        cpu.step();
        let mut over = Cpu8086::new();
        over.from_snapshot(&cpu.to_snapshot()).unwrap();
        let goal = over.over_goal();
        assert_eq!(run(&mut over, goal), Stop::Goal);
        assert_eq!(phys_addr(over.regs.cs, over.regs.ip), lines[&9]);
        cpu.step();
        let goal = cpu.out_goal();
        assert_eq!(run(&mut cpu, goal), Stop::Goal);
        assert_eq!(phys_addr(cpu.regs.cs, cpu.regs.ip), lines[&9]);
    }

    #[test]
    fn data_comments_and_labels_are_not_code() {
        let (_, lines) = load("org 100h\n; note\nstart:\nmov ax, 1 ; db\nhlt\nv db 1\nw: dw 2\n");
        assert_eq!(lines.keys().copied().collect::<Vec<_>>(), [4, 5]);
        assert_eq!(nearest_code_line(&lines, 2).unwrap().0, 4);
        assert_eq!(nearest_code_line(&lines, 6), None);
    }
}

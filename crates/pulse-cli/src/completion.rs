//! Shell completion. `pulse completion powershell` prints a script for PowerShell 5.1 and 7; add it to the profile
//! with `pulse completion powershell | Out-String | Invoke-Expression`. Commands and options come from the
//! operation table, so the completion never drifts from what the CLI accepts.

use crate::options::GLOBAL;

pub fn powershell() -> String {
    let mut commands: Vec<(String, Vec<String>)> = pulse_ipc::spec::operations()
        .iter()
        .map(|o| {
            let mut opts: Vec<String> = o
                .arguments
                .iter()
                .map(|a| format!("--{}", a.name))
                .collect();
            opts.extend(GLOBAL.iter().map(|g| format!("--{g}")));
            (o.name.to_owned(), opts)
        })
        .collect();
    commands.push(("help".into(), vec![]));
    commands.push(("completion".into(), vec!["powershell".into()]));
    let table: Vec<String> = commands
        .iter()
        .map(|(c, opts)| {
            let quoted: Vec<String> = opts.iter().map(|o| format!("'{o}'")).collect();
            format!("    '{c}' = @({})", quoted.join(", "))
        })
        .collect();
    format!(
        r#"# Pulse CLI completion for PowerShell. Load it with:
#   pulse completion powershell | Out-String | Invoke-Expression
Register-ArgumentCompleter -Native -CommandName 'pulse', 'pulse.exe' -ScriptBlock {{
  param($wordToComplete, $commandAst, $cursorPosition)
  $commands = [ordered]@{{
{}
  }}
  $words = @($commandAst.CommandElements | Select-Object -Skip 1 | ForEach-Object {{ $_.ToString() }})
  if ($wordToComplete) {{ $words = @($words | Select-Object -SkipLast 1) }}
  if ($words.Count -eq 0) {{
    $candidates = @($commands.Keys) + @('--mcp')
  }} else {{
    $used = @($words | ForEach-Object {{ ($_ -split '=')[0] }})
    $candidates = @($commands[$words[0]] | Where-Object {{ $used -notcontains $_ }})
  }}
  $candidates | Where-Object {{ $_ -like "$wordToComplete*" }} | ForEach-Object {{
    [System.Management.Automation.CompletionResult]::new($_, $_, 'ParameterValue', $_)
  }}
}}
"#,
        table.join("\n")
    )
}

#[cfg(test)]
mod tests {
    #[test]
    fn every_command_and_option_is_offered() {
        let script = super::powershell();
        for o in pulse_ipc::spec::operations() {
            assert!(script.contains(&format!("'{}' = @(", o.name)), "{}", o.name);
            for a in &o.arguments {
                assert!(
                    script.contains(&format!("'--{}'", a.name)),
                    "{} --{}",
                    o.name,
                    a.name
                );
            }
        }
        assert!(
            script.contains("'--json'") && script.contains("Register-ArgumentCompleter -Native")
        );
        assert!(script.contains("'completion' = @('powershell')"));
    }
}

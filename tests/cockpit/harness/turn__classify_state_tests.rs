use super::*;

#[test]
fn installs_builds_and_extractions_change_system_or_build_state() {
    for command in [
        "apt-get update && apt-get install -y git python3",
        "sudo apt-get install -y nginx",
        "DEBIAN_FRONTEND=noninteractive apt-get install -y gcc",
        "apt-get source pmars",
        "dpkg -i pkg.deb",
        "pacman -Syu",
        "pip install requests",
        "python3 -m pip install flask",
        "uv pip install pytest",
        "npm install",
        "npm run build",
        "cargo build --release",
        "go build ./...",
        "make -j4",
        "gcc -O2 -o prog prog.c",
        "./configure --prefix=/usr/local && make && make install",
        "cmake --build build",
        "tar xzf archive.tar.gz",
        "unzip data.zip",
        "curl -sSLo out.bin https://example.test/x",
        "wget https://example.test/x",
        "git clone https://example.test/r.git",
        "systemctl restart nginx",
        "mkdir -p /app/build",
        "cp a b",
        "sed -i 's/a/b/' conf",
        "cat > /etc/app.conf",
        "echo ok >> log.txt",
        "bash -c 'apt-get install -y curl'",
        "true | tee out.txt",
    ] {
        assert!(
            command_changes_system_or_build_state(command),
            "should change state: {command}"
        );
    }
}

#[test]
fn inspection_probes_and_quoted_operators_do_not_change_state() {
    for command in [
        "ls -la /app",
        "cat /etc/os-release",
        "which python3 gcc make",
        "python3 --version",
        "python3 solve.py",
        "dpkg -l | grep nginx",
        "apt list --installed",
        "pip list",
        "npm test",
        "cargo test",
        "git status",
        "git diff HEAD~1",
        "tar tf archive.tar",
        "curl -s https://example.test/x",
        "curl -s -o /dev/null -w '%{http_code}' http://localhost:8080",
        "wget --spider https://example.test/x",
        "systemctl status nginx",
        "echo 'cargo build'",
        "echo \"a && make\"",
        "grep \"a > b\" file.txt",
        "grep 'x > y' file.txt",
        "python3 -c \"print(2 > 1)\"",
        "grep -rn needle . 2>/dev/null",
        "ls missing 2>&1",
        "sed -n '1,10p' file",
        "uname -a; id; df -h",
        "pacman -Ss nginx",
        "python3 - <<'EOF'\nimport os\nos.system('make')\nEOF",
    ] {
        assert!(
            !command_changes_system_or_build_state(command),
            "should not change state: {command}"
        );
    }
}

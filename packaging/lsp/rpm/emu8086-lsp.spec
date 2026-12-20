Name:           emu8086-lsp
Version:        0.1.0
Release:        1%{?dist}
Summary:        Language Server Protocol implementation for 8086 assembly

License:        MIT
URL:            https://github.com/1jehuang/emu8086-replica
Source0:        %{name}-%{version}.tar.gz

BuildRequires:  cargo
BuildRequires:  rust

%description
Language Server Protocol (LSP) server for 8086 / emu8086 assembly,
providing diagnostics, hover documentation, and completion.

%prep
%autosetup

%build
cargo build --release -p emu8086-lsp

%install
install -Dm755 target/release/emu8086-lsp %{buildroot}%{_bindir}/emu8086-lsp

%files
%{_bindir}/emu8086-lsp

%changelog
* Sat Nov 28 2026 Emir Bera Soguk <emir@localhost> - 0.1.0-1
- Initial package

Name:           retroproc-lsp
Version:        0.1.0
Release:        1%{?dist}
Summary:        Language Server Protocol implementation for 8086 assembly

License:        MIT
URL:            https://github.com/emirberasoguk/retroproc
Source0:        %{name}-%{version}.tar.gz

BuildRequires:  cargo
BuildRequires:  rust

%description
Language Server Protocol (LSP) server for 8086 / emu8086 assembly,
providing diagnostics, hover documentation, and completion.

%prep
%autosetup

%build
cargo build --release -p retroproc-lsp

%install
install -Dm755 target/release/retroproc-lsp %{buildroot}%{_bindir}/retroproc-lsp

%files
%{_bindir}/retroproc-lsp

%changelog
* Sat Nov 28 2026 Emir Bera Soguk <emir@localhost> - 0.1.0-1
- Initial package

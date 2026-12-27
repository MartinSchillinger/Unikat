# The RPM package, built by build-rpm.sh. It passes in app_version and
# app_files, the folder with everything that gets installed.

# The programs are packed exactly as they were built.
%global debug_package %{nil}
%global __os_install_post %{nil}
%global _build_id_links none
# Every supported distribution reads zstd; RPM's default differs per system.
%global _binary_payload w19T0.zstdio

Name:           unikat
Version:        %{app_version}
Release:        1
Summary:        Finds and removes duplicate files
License:        GPL-3.0-only
URL:            https://github.com/MartinSchillinger/Unikat
Vendor:         Martin Schillinger

# Distributions name their packages differently, but all of them provide the
# libraries by file name. rpmbuild finds the linked ones by itself; these are
# loaded while Unikat runs.
Requires:       libvulkan.so.1()(64bit)
Requires:       libwayland-client.so.0()(64bit)
# Opens links.
Requires:       xdg-utils
# Owns the icon folders.
Requires:       hicolor-icon-theme
# Without a graphics driver for Vulkan, no window opens. Fedora and RHEL have
# all of Mesa's in one package. openSUSE installs the one for the graphics
# card by itself and only needs the one that works without a card. A name that
# a distribution does not know is ignored.
Recommends:     mesa-vulkan-drivers
Recommends:     libvulkan_lvp

%description
Unikat finds files with identical content, in folders on your computer and in
OneDrive, and removes the copies by rules you set.

%install
cp -a %{app_files}/. %{buildroot}/

%files
%license /usr/share/licenses/unikat/LICENSE
/usr/bin/unikat
/usr/share/applications/unikat.desktop
/usr/share/icons/hicolor/*/apps/unikat.png

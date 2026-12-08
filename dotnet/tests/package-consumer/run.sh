#!/bin/sh
# Uses the packed packages the way a reader of nuget.org would: a new console project takes Textree,
# Textree.Ingest and Textree.Mcp from a folder of packages, everything else from nuget.org, and runs Program.cs.
#   dotnet/tests/package-consumer/run.sh <folder with the .nupkg files>
# POSIX sh, so that it also runs in an Alpine image.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
# NuGet on Windows reads a Windows path: Git Bash gives one with pwd -W, other shells refuse the flag.
packages=$(cd "${1:?usage: run.sh <folder with the .nupkg files>}" && { pwd -W 2>/dev/null || pwd; })
version=$(ls "$packages" | sed -n 's/^Textree\.\([0-9].*\)\.nupkg$/\1/p')
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
# A cache of its own: the machine's may hold another build of the same version.
export NUGET_PACKAGES="$work/cache"
mkdir "$work/consumer"
cd "$work/consumer"
cat > nuget.config <<EOF
<configuration>
  <packageSources>
    <clear />
    <add key="built" value="$packages" />
    <add key="nuget" value="https://api.nuget.org/v3/index.json" />
  </packageSources>
  <packageSourceMapping>
    <packageSource key="built"><package pattern="Textree" /><package pattern="Textree.*" /></packageSource>
    <packageSource key="nuget"><package pattern="*" /></packageSource>
  </packageSourceMapping>
</configuration>
EOF
cat > consumer.csproj <<EOF
<Project Sdk="Microsoft.NET.Sdk">
  <PropertyGroup>
    <OutputType>Exe</OutputType>
    <TargetFramework>net10.0</TargetFramework>
    <ImplicitUsings>enable</ImplicitUsings>
    <Nullable>enable</Nullable>
  </PropertyGroup>
  <ItemGroup>
    <PackageReference Include="Textree" Version="[$version]" />
    <PackageReference Include="Textree.Ingest" Version="[$version]" />
    <PackageReference Include="Textree.Mcp" Version="[$version]" />
  </ItemGroup>
</Project>
EOF
cp "$here/Program.cs" .
dotnet run -c Release

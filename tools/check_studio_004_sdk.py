"""Check the two ABI declarations with MSVC. No outputs are linked."""
from pathlib import Path
import subprocess
vc=max(Path("C:/Program Files (x86)/Microsoft Visual Studio").glob("*/*/VC/Tools/MSVC/*"))
sdk=max(Path("C:/Program Files (x86)/Windows Kits/10/Include").glob("*"))
print(vc,sdk,flush=True)
for arch in ['x64','x86']:
    subprocess.run([vc/f"bin/Hostx64/{arch}/cl.exe","/Zs","/std:c++17",
        f"/I{vc}/include",f"/I{sdk}/shared",f"/I{sdk}/um",f"/I{sdk}/ucrt","tools/studio_004_sdk.cpp"],check=True)
    print(arch,"signatures, sizes, alignment and all offsets passed",flush=True)

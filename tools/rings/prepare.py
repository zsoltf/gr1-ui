#!/usr/bin/env python3
"""Prepare the pinned public Rings source; never execute DSP or touch a device."""
import argparse
from pathlib import Path
import subprocess
from build import REVISION, STMLIB_REVISION, git


def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--source-root',type=Path,default=Path(__file__).resolve().parents[2]/'device-build/rings-source')
    source=parser.parse_args().source_root.resolve()
    if not (source/'.git').exists():
        if source.exists() and any(source.iterdir()):
            raise ValueError('Refusing a nonempty source destination')
        source.mkdir(parents=True,exist_ok=True)
        subprocess.run(['git','init',str(source)],check=True)
        subprocess.run(['git','-C',str(source),'fetch','--depth','1','https://github.com/pichenettes/eurorack.git',REVISION],check=True)
        subprocess.run(['git','-C',str(source),'checkout','--detach','FETCH_HEAD'],check=True)
        subprocess.run(['git','-C',str(source),'submodule','update','--init','--depth','1','stmlib'],check=True)
    assert git(source,'rev-parse','HEAD')==REVISION
    assert git(source/'stmlib','rev-parse','HEAD')==STMLIB_REVISION
    print(source)


if __name__=='__main__':
    main()

from os import PathLike
from typing import Any, Literal

Format = Literal[
    "auto",
    "comsol-mph",
    "abaqus-inp",
    "fluent-hdf5",
    "hfss-aedt",
    "ansys-mechanical",
    "icepak-tzr",
    "flotherm-floxml",
    "flotherm-pack",
]

def inspect(
    path: str,
    format: Format = "auto",
    include_paths: bool = False,
    summary: bool = False,
) -> dict[str, Any]: ...

def scan(
    paths: list[str],
    recursive: bool = True,
    include_paths: bool = False,
    summary: bool = False,
) -> list[dict[str, Any]]: ...

def comsol_settings(path: str | PathLike[str]) -> dict[str, Any]: ...
def comsol_diff(before: str | PathLike[str], after: str | PathLike[str]) -> list[dict[str, Any]]: ...
def comsol_vtu(path: str | PathLike[str], output: str | PathLike[str], sequence: str | None = None) -> None: ...
def comsol_mesh_summary(path: str | PathLike[str]) -> dict[str, Any]: ...
def comsol_solutions(path: str | PathLike[str]) -> list[dict[str, Any]]: ...
def comsol_solution(path: str | PathLike[str], sequence: str | None = None, solnum: int | None = None) -> dict[str, Any]: ...

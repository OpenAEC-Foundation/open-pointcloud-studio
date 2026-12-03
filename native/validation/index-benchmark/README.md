# Reproduce the index measurements on field scans

On Linux, run the published or locally built Studio executable against the PCL room scan and pye57’s Cartesian and spherical E57 scans. The suite uses Python 3.8 or newer, GNU time at `/usr/bin/time`, and `lscpu` from util-linux.

```sh
python3 native/validation/index-benchmark/run.py /path/to/open-pointcloud-studio \
  --storage "source and cache on local NVMe SSD" > index-report.json
```

Each online invocation downloads about 19 MiB into a temporary directory. Each invocation checks all three source hashes. For offline runs, put the pinned files named in the script in one directory and pass `--inputs DIRECTORY`. Set `TMPDIR` to choose where the suite creates its temporary files. Describe the input and cache storage used on your machine in `--storage`.

For each scan the suite runs three pairs of processes. The first process builds an index in an empty application cache. The second opens that index. Each result must match the reference point count and the persisted leaf payload. The second process must preserve the binary index and preview files’ identities, sizes and modification times. Studio can refresh the descriptive JSON header on reopen. The operating system’s file cache is left in place. Source hashing precedes the measurement.

The JSON records the executable version and digest, CPU, available logical CPUs, system RAM, OS, storage and Rayon thread setting. Wall time covers process startup through exit. Peak resident memory is measured by GNU time in KiB per Studio process. The measurements cover CLI indexing and reuse. For interactive loading, rendering and larger field datasets see [the test data](../../TEST_DATA.md).

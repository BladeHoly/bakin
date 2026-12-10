package main

import "golang.org/x/sys/windows"

// Free space on the volume, in GB (-1 if unknown).
func freeGB(volume string) float64 {
	var free uint64
	p, err := windows.UTF16PtrFromString(volume)
	if err != nil || windows.GetDiskFreeSpaceEx(p, &free, nil, nil) != nil {
		return -1
	}
	return float64(free) / (1 << 30)
}

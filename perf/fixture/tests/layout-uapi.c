#include <stddef.h>
#include <stdio.h>
#include <sys/ioctl.h>
#include <linux/fs.h>
#include <linux/fiemap.h>
#include <linux/btrfs.h>
#include <linux/stat.h>

int main(void) {
    printf("%zu %zu %zu %zu %lu %lu %lu %u %zu %zu\n",
           sizeof(struct fiemap), sizeof(struct fiemap_extent),
           sizeof(struct btrfs_ioctl_fs_info_args), sizeof(struct btrfs_ioctl_get_subvol_info_args),
           (unsigned long)FS_IOC_FIEMAP, (unsigned long)BTRFS_IOC_FS_INFO,
           (unsigned long)BTRFS_IOC_GET_SUBVOL_INFO, STATX_MNT_ID_UNIQUE,
           offsetof(struct btrfs_ioctl_fs_info_args, sectorsize),
           offsetof(struct btrfs_ioctl_get_subvol_info_args, uuid));
    return 0;
}

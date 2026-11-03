/* esame — extent-same (FIDEDUPERANGE) micro-benchmark helper.
 *
 * Measures the userspace-visible cost of the file-extent-same ioctl
 * (FIDEDUPERANGE, historically BTRFS_IOC_FILE_EXTENT_SAME) against a
 * pre-built pool of file pairs, so hyperfine only times open + N ioctl
 * calls. Kernel note: this host's uapi (7.1.0-debplus.1) has no src_fd
 * field; the ioctl fd IS the source, dests live in info[].dest_fd.
 *
 * Subcommands:
 *   esame setup  <root> <fresh|shared|differ> <pool> <pairs> <blocks> [bs]
 *   esame run    <root> <fresh|shared|differ|open> <pool> <npairs> <calls> <k|all> <blocks> <bs>
 *   esame fiemap <file>
 *
 * One invocation consumes `npairs` pairs from the pool and issues `calls`
 * ioctls per pair. Batching pairs drowns process-startup noise on busy
 * hosts inside real ioctl work.
 *
 * Pool types: fresh = identical, unshared (dedupe does real merge work);
 * shared = pre-deduped (repeat calls are no-op scans); differ = every
 * dest block differs (kernel compares and refuses). `open` consumes a
 * fresh pool but never ioctls — process/open baseline. Every scenario
 * gets its own pool because fresh pairs are single-use; idempotent
 * pools (shared/differ) could share, but uniform pools keep the
 * accounting simple.
 *
 * exit: 0 ok, 1 usage/io, 2 pool exhausted, 3 unexpected status,
 * 4 unexpected differs, 5 bad geometry, 6 setup verify failed.
 */
#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <inttypes.h>
#include <linux/fiemap.h>
#include <linux/fs.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/file.h>
#include <sys/ioctl.h>
#include <sys/stat.h>
#include <unistd.h>

#ifndef FIDEDUPERANGE
#define FIDEDUPERANGE _IOWR(0x94, 54, struct file_dedupe_range)
#endif

static void die(const char *msg)
{
	fprintf(stderr, "esame: %s: %s\n", msg, strerror(errno));
	exit(1);
}

/* splitmix64 seed, xorshift64* stream: deterministic, incompressible. */
static uint64_t sm64(uint64_t x)
{
	x += 0x9e3779b97f4a7c15ULL;
	x = (x ^ (x >> 30)) * 0xbf58476d1ce4e5b9ULL;
	x = (x ^ (x >> 27)) * 0x94d049bb133111ebULL;
	return x ^ (x >> 31);
}

static void fill_block(uint8_t *buf, uint64_t pair, uint64_t variant,
		       uint64_t block, size_t bs)
{
	uint64_t s = sm64(pair * 1000003ULL + variant * 7919ULL +
			  block * 31ULL + 1);
	size_t i = 0;
	for (; i + sizeof(uint64_t) <= bs; i += sizeof(uint64_t)) {
		s ^= s << 13;
		s ^= s >> 7;
		s ^= s << 17;
		uint64_t v = s * 2685821657736338717ULL;
		memcpy(buf + i, &v, sizeof v);
	}
	if (i < bs) {
		s ^= s << 13;
		s ^= s >> 7;
		s ^= s << 17;
		uint64_t v = s * 2685821657736338717ULL;
		memcpy(buf + i, &v, bs - i);
	}
}

static void write_file(const char *path, uint64_t pair, uint64_t variant,
		       uint64_t blocks, size_t bs)
{
	int fd = open(path, O_WRONLY | O_CREAT | O_TRUNC, 0644);
	if (fd < 0)
		die(path);
	uint8_t *buf = malloc(bs);
	if (!buf)
		die("malloc");
	for (uint64_t b = 0; b < blocks; b++) {
		fill_block(buf, pair, variant, b, bs);
		if (write(fd, buf, bs) != (ssize_t)bs)
			die(path);
	}
	free(buf);
	if (fdatasync(fd))
		die(path);
	close(fd);
}

static void pair_paths(char *pa, size_t na, char *pb, size_t nb,
		       const char *root, const char *pool, int idx)
{
	snprintf(pa, na, "%s/%s/pair-%06d/a", root, pool, idx);
	snprintf(pb, nb, "%s/%s/pair-%06d/b", root, pool, idx);
}
/* one whole-file dedupe for `setup shared`; verifies it actually merged. */
static void dedupe_whole(const char *a, const char *b, uint64_t len)
{
	int fa = open(a, O_RDWR), fb = open(b, O_RDWR);
	if (fa < 0)
		die(a);
	if (fb < 0)
		die(b);
	struct {
		struct file_dedupe_range hdr;
		struct file_dedupe_range_info info[1];
	} req;
	memset(&req, 0, sizeof req);
	req.hdr.src_length = len;
	req.hdr.dest_count = 1;
	req.info[0].dest_fd = fb;
	if (ioctl(fa, FIDEDUPERANGE, &req) < 0)
		die("FIDEDUPERANGE(setup shared)");
	if (req.info[0].status != FILE_DEDUPE_RANGE_SAME ||
	    req.info[0].bytes_deduped != len) {
		fprintf(stderr,
			"esame: shared-pool verify failed: status=%d "
			"bytes=%llu want %llu\n",
			req.info[0].status,
			(unsigned long long)req.info[0].bytes_deduped,
			(unsigned long long)len);
		exit(6);
	}
	close(fa);
	close(fb);
}

static int cmd_setup(const char *root, const char *type, const char *pool,
		     int pairs, uint64_t blocks, size_t bs)
{
	char pdir[4096], pmeta[4200], pa[4200], pb[4200], pdirn[4200];
	snprintf(pdir, sizeof pdir, "%s/%s", root, pool);
	if (mkdir(pdir, 0755) && errno != EEXIST)
		die(pdir);
	snprintf(pmeta, sizeof pmeta, "%s/pairs", pdir);
	FILE *mf = fopen(pmeta, "w");
	if (!mf)
		die(pmeta);
	fprintf(mf, "%d\n", pairs);
	fclose(mf);
	/* variant 1 for `differ`: every dest block differs from src. */
	uint64_t dest_variant = strcmp(type, "differ") == 0 ? 1 : 0;
	uint64_t len = blocks * bs;
	fprintf(stderr, "esame: setup pool %s (%s): %d pairs x 2 files x %"
			PRIu64 " blocks x %zu B (%" PRIu64 " MiB/pair)\n",
		pool, type, pairs, blocks, bs, len >> 20);
	for (int i = 0; i < pairs; i++) {
		snprintf(pdirn, sizeof pdirn, "%s/pair-%06d", pdir, i);
		if (mkdir(pdirn, 0755) && errno != EEXIST)
			die(pdirn);
		pair_paths(pa, sizeof pa, pb, sizeof pb, root, pool, i);
		write_file(pa, i, 0, blocks, bs);
		write_file(pb, i, dest_variant, blocks, bs);
		if (strcmp(type, "shared") == 0)
			dedupe_whole(pa, pb, len);
	}
	return 0;
}

static int read_pairs(const char *root, const char *pool)
{
	char pmeta[4200];
	snprintf(pmeta, sizeof pmeta, "%s/%s/pairs", root, pool);
	FILE *mf = fopen(pmeta, "r");
	if (!mf)
		die(pmeta);
	int n;
	if (fscanf(mf, "%d", &n) != 1 || n <= 0) {
		fclose(mf);
		fprintf(stderr, "esame: bad %s\n", pmeta);
		exit(2);
	}
	fclose(mf);
	return n;
}

/* flock'd cursor: each invocation takes the next pair. Fresh pairs are
 * single-use because the first run merges their extents. */
static int take_pair(const char *root, const char *pool, const char *mode,
		     int pairs)
{
	char cur[4200];
	snprintf(cur, sizeof cur, "%s/%s/cursor.%s", root, pool, mode);
	int fd = open(cur, O_RDWR | O_CREAT, 0644);
	if (fd < 0)
		die(cur);
	if (flock(fd, LOCK_EX))
		die("flock");
	char buf[32] = { 0 };
	ssize_t r = read(fd, buf, sizeof buf - 1);
	if (r < 0)
		die("read cursor");
	int idx = atoi(buf);
	if (idx >= pairs) {
		flock(fd, LOCK_UN);
		close(fd);
		fprintf(stderr,
			"esame: pool %s/%s exhausted (%d pairs)\n",
			pool, mode, pairs);
		exit(2);
	}
	if (ftruncate(fd, 0) || lseek(fd, 0, SEEK_SET))
		die("cursor rewind");
	if (dprintf(fd, "%d\n", idx + 1) < 0)
		die("cursor write");
	flock(fd, LOCK_UN);
	close(fd);
	return idx;
}

static int cmd_run(const char *root, const char *mode, const char *pool,
		   int npairs, uint64_t calls, uint64_t k, uint64_t blocks,
		   size_t bs)
{
	int pairs = read_pairs(root, pool);
	int want_differ = strcmp(mode, "differ") == 0;
	int want = want_differ ? FILE_DEDUPE_RANGE_DIFFERS
			       : FILE_DEDUPE_RANGE_SAME;
	uint64_t len_all = blocks * bs;
	uint64_t call_len = k == 0 ? len_all : k * bs;
	if (npairs <= 0 || call_len == 0 || call_len > len_all ||
	    len_all % call_len || calls * call_len > len_all) {
		fprintf(stderr,
			"esame: bad geometry: npairs=%d calls=%" PRIu64
			" k=%" PRIu64 " blocks=%" PRIu64 " bs=%zu\n",
			npairs, calls, k, blocks, bs);
		exit(5);
	}
	for (int p = 0; p < npairs; p++) {
		int idx = take_pair(root, pool, mode, pairs);
		char pa[4200], pb[4200];
		pair_paths(pa, sizeof pa, pb, sizeof pb, root, pool, idx);
		int fa = open(pa, O_RDWR), fb = open(pb, O_RDWR);
		if (fa < 0)
			die(pa);
		if (fb < 0)
			die(pb);
		struct {
			struct file_dedupe_range hdr;
			struct file_dedupe_range_info info[1];
		} req;
		memset(&req, 0, sizeof req);
		req.hdr.dest_count = 1;
		req.info[0].dest_fd = fb;
		for (uint64_t c = 0; c < calls; c++) {
			if (strcmp(mode, "open") == 0)
				continue; /* baseline: open+close only */
			req.hdr.src_offset = c * call_len;
			req.hdr.src_length = call_len;
			req.info[0].dest_offset = c * call_len;
			if (ioctl(fa, FIDEDUPERANGE, &req) < 0)
				die("FIDEDUPERANGE");
			if (req.info[0].status != want) {
				fprintf(stderr,
					"esame: pair %d call %llu "
					"(off %llu, len %llu) status=%d "
					"want %d\n",
					idx, (unsigned long long)c,
					(unsigned long long)req.hdr.src_offset,
					(unsigned long long)req.hdr.src_length,
					req.info[0].status, want);
				exit(want == FILE_DEDUPE_RANGE_SAME ? 3 : 4);
			}
			if (want == FILE_DEDUPE_RANGE_SAME &&
			    req.info[0].bytes_deduped != call_len) {
				fprintf(stderr,
					"esame: pair %d call %llu deduped %llu"
					" want %llu\n",
					idx, (unsigned long long)c,
					(unsigned long long)req.info[0]
						.bytes_deduped,
					(unsigned long long)call_len);
				exit(3);
			}
		}
		close(fa);
		close(fb);
	}
	return 0;
}

static int cmd_fiemap(const char *path)
{
	int fd = open(path, O_RDONLY);
	if (fd < 0)
		die(path);
	enum { NEXP = 64 };
	struct fiemap *fm = calloc(1, sizeof *fm +
					 NEXP * sizeof(struct fiemap_extent));
	if (!fm)
		die("malloc");
	uint32_t total = 0, shared = 0;
	uint64_t start = 0;
	for (;;) {
		fm->fm_start = start;
		fm->fm_length = FIEMAP_MAX_OFFSET - start;
		fm->fm_flags = FIEMAP_FLAG_SYNC;
		fm->fm_extent_count = NEXP;
		fm->fm_mapped_extents = 0;
		if (ioctl(fd, FS_IOC_FIEMAP, fm))
			die("FIEMAP");
		if (fm->fm_mapped_extents == 0)
			break;
		for (uint32_t i = 0; i < fm->fm_mapped_extents; i++) {
			total++;
			if (fm->fm_extents[i].fe_flags & FIEMAP_EXTENT_SHARED)
				shared++;
			start = fm->fm_extents[i].fe_logical +
				fm->fm_extents[i].fe_length;
			if (fm->fm_extents[i].fe_flags & FIEMAP_EXTENT_LAST)
				goto done;
		}
		if (fm->fm_mapped_extents < NEXP)
			break;
	}
done:
	printf("%s extents=%u shared=%u\n", path, total, shared);
	free(fm);
	close(fd);
	return 0;
}

int main(int argc, char **argv)
{
	if (argc >= 7 && argc <= 8 && strcmp(argv[1], "setup") == 0) {
		int pairs = atoi(argv[5]);
		uint64_t blocks = strtoull(argv[6], NULL, 0);
		size_t bs = argc == 8
				    ? (size_t)strtoull(argv[7], NULL, 0)
				    : 4096;
		if (pairs <= 0 || blocks == 0 || bs == 0 || bs > (1u << 20))
			return 1;
		return cmd_setup(argv[2], argv[3], argv[4], pairs, blocks, bs);
	}
	if (argc == 10 && strcmp(argv[1], "run") == 0) {
		int npairs = atoi(argv[5]);
		uint64_t calls = strtoull(argv[6], NULL, 0);
		uint64_t k = strcmp(argv[7], "all") == 0
				     ? 0
				     : strtoull(argv[7], NULL, 0);
		uint64_t blocks = strtoull(argv[8], NULL, 0);
		size_t bs = (size_t)strtoull(argv[9], NULL, 0);
		if (npairs <= 0 || calls == 0 ||
		    (k == 0 && strcmp(argv[7], "all")))
			return 1;
		return cmd_run(argv[2], argv[3], argv[4], npairs, calls, k,
			       blocks, bs);
	}
	if (argc == 3 && strcmp(argv[1], "fiemap") == 0)
		return cmd_fiemap(argv[2]);
	fprintf(stderr,
		"usage:\n"
		"  esame setup <root> <fresh|shared|differ> <pool> <pairs> <blocks> [bs]\n"
		"  esame run <root> <fresh|shared|differ|open> <pool> <npairs> <calls> <k|all> <blocks> <bs>\n"
		"  esame fiemap <file>\n");
	return 1;
}

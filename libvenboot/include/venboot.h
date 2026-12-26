#ifndef VENBOOT_H
#define VENBOOT_H

#include <stdbool.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

enum venboot_slot {
	VENBOOT_SLOT_A = 0,
	VENBOOT_SLOT_B = 1,
};

struct venboot_slot_info {
	bool active;
	bool successful;
	bool unbootable;
	uint8_t priority;
	uint8_t retries;
};

/* All functions return -1 on failure, see venboot_last_error(). */

int venboot_current_slot(void);
int venboot_boot_lun(void);

/* These need root and return 0 on success. */
int venboot_slot_info(int slot, struct venboot_slot_info *info);
int venboot_mark_successful(int slot);
int venboot_set_active(int slot);

/* Message of the last failed call on this thread. */
const char *venboot_last_error(void);

#ifdef __cplusplus
}
#endif

#endif

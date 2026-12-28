include ../rust/app.mk
CC ?= cc
# LVGL and the pictures are not what is tested here, so without warnings.
CFLAGS ?= -std=gnu11 -O2 -g -w -U_FORTIFY_SOURCE -D_FORTIFY_SOURCE=2 -ffunction-sections -fdata-sections
ROOT := ../..
INCLUDES := $(addprefix -I$(ROOT)/,src src/core src/driver src/player lib/lvgl lib/lvgl/lvgl lib/lvgl/src lib/log/include lib/minIni/src lib/esp-loader/include lib/linux/include)
PRODUCTS := HDZGOGGLE HDZBOXPRO HDZGOGGLE2
OUT ?= build
STORIES ?= 288
IMAGES_HDZGOGGLE := goggle
IMAGES_HDZBOXPRO := boxpro
IMAGES_HDZGOGGLE2 := goggle2
# The part of the menu that is still C.
MENU ?= $(wildcard $(ROOT)/src/ui/*.c)
MAKEFLAGS += -j$(shell nproc)

.PHONY: run clean $(PRODUCTS)
run: $(PRODUCTS)

LVGL := $(patsubst $(ROOT)/%.c,$(OUT)/%.o,$(shell find $(ROOT)/lib/lvgl/lvgl $(ROOT)/src/fonts -name '*.c'))
$(OUT)/lvgl.a: $(LVGL)
	rm -f $@
	ar rcs $@ $^
$(OUT)/%.o: $(ROOT)/%.c
	@mkdir -p $(@D)
	$(CC) $(CFLAGS) -DHDZGOGGLE2=1 $(INCLUDES) -c $< -o $@

$(PRODUCTS): $(OUT)/lvgl.a
	$(CC) $(CFLAGS) -D$@=1 $(INCLUDES) -rdynamic ui.c $(MENU) $(wildcard $(ROOT)/src/image/$(IMAGES_$@)/*.c) $(ROOT)/lib/minIni/src/minIni.c $(ROOT)/lib/log/src/log.c \
	    $(call RUST_APP_FOR,$@) $(OUT)/lvgl.a -lm -ldl -o $(OUT)/ui_$@
	./run.sh $(OUT)/ui_$@ $(STORIES) > $(OUT)/$@.txt
	gzip -dc expected/$@.txt.gz | cmp - $(OUT)/$@.txt
	@echo "$@: the menu is as in C"

clean:
	rm -rf build

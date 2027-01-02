include ../rust/app.mk
CC ?= cc
# LVGL and the pictures are not what is tested here, so without warnings.
CFLAGS ?= -std=gnu11 -O2 -g -w -U_FORTIFY_SOURCE -D_FORTIFY_SOURCE=2 -ffunction-sections -fdata-sections
ROOT := ../..
INCLUDES := $(addprefix -I$(ROOT)/,src src/core src/driver src/player lib/lvgl lib/lvgl/lvgl lib/lvgl/src lib/log/include lib/minIni/src lib/esp-loader/include lib/linux/include)
PRODUCTS := HDZGOGGLE HDZBOXPRO HDZGOGGLE2
OUT ?= build
STORIES ?= 288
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
	$(CC) $(CFLAGS) -D$@=1 $(INCLUDES) -rdynamic ui.c $(ROOT)/lib/minIni/src/minIni.c $(ROOT)/lib/log/src/log.c \
	    $(call RUST_APP_FOR,$@) $(OUT)/lvgl.a -lm -ldl -o $(OUT)/ui_$@
	OLD_KEYS=1 ./run.sh $(OUT)/ui_$@ $(STORIES) > $(OUT)/old-$@.txt
	python3 behavior.py compare expected/behavior-$@.txt.gz $(OUT)/old-$@.txt
	CHECK=ways ./run.sh $(OUT)/ui_$@ 21 > $(OUT)/ways-$@.txt && ! grep -a -B1 "WRONG\|ended with" $(OUT)/ways-$@.txt
	CHECK=looks ./run.sh $(OUT)/ui_$@ 12 > $(OUT)/looks-$@.txt && ! grep -a "WRONG\|ended with" $(OUT)/looks-$@.txt
	CHECK=card ./run.sh $(OUT)/ui_$@ 2 > $(OUT)/card-$@.txt && ! grep -a "WRONG\|ended with" $(OUT)/card-$@.txt
	CHECK=browser ./run.sh $(OUT)/ui_$@ 2 > $(OUT)/browser-$@.txt && ! grep -a "WRONG\|ended with" $(OUT)/browser-$@.txt
	./run.sh $(OUT)/ui_$@ $(STORIES) > $(OUT)/$@.txt
	! grep -a WRONG $(OUT)/$@.txt
	gzip -dc expected/$@.txt.gz | cmp - $(OUT)/$@.txt
	@echo "$@: the menu is as recorded"

clean:
	rm -rf build

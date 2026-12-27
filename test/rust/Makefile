.PHONY: run
# The app has code for each product. The rest of the workspace is the same for all.
run:
	cd ../../rust && cargo test --quiet --locked --workspace --features app/goggle2
	cd ../../rust && cargo test --quiet --locked --package app --features goggle
	cd ../../rust && cargo test --quiet --locked --package app --features boxpro
	cd ../../rust && cargo test --quiet --locked --package app --features goggle2,emulator

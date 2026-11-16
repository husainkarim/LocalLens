dev_run:
	cargo watch -q -c -w src/ -x run
dev_test:
	cargo watch -q -c -w tests/ -x 'test -q quick_dev -- --nocapture'

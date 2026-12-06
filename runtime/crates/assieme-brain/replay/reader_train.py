"""Fine-tune a LoRA adapter on Qwen3.5-0.8B (Unsloth, 16-bit, never QLoRA) from one fold's train.jsonl.

Runs on the PC, not the Mac. Rows are {"prompt": text, "completion": " stuck" | " progress"}; loss is on the completion only
(TRL's default for prompt/completion rows). Writes the PEFT adapter, the tokenizer and manifest.json into --out.

PC setup (Windows, RTX 4070 Ti SUPER 16 GB): Unsloth Studio's own packages (unsloth, transformers 5, trl, torch CUDA).
Its venv launcher cannot follow its Python junction over SSH, so run the base interpreter with Studio's site-packages
added (run.py does site.addsitedir, then runpy), and set CC to Triton's bundled TinyCC
(...\\unsloth_studio\\Lib\\site-packages\\triton\\runtime\\tcc\\tcc.exe) or training stops with "Failed to find C compiler".
  python run.py fold-0\\train.jsonl --base unsloth/Qwen3.5-0.8B --out adapters\\fold-0   # --max-steps 50 for the smoke run

--dry-run needs none of that: it reads the file and writes the manifest with the fields it cannot know set to null.
Length rule: a row over 4096 tokens is dropped and counted; above 2% dropped the run stops. Without a tokenizer a
dry run cannot count tokens, so rows_dropped and dropped_share stay null and rows_over_4096_chars (rows that might be
too long, since tokens never outnumber characters) is reported instead.

Loss is meant to cover the answer word only (1 token, 2 at most if TRL appends the end-of-sequence token): before
training, the first row is run through the trainer's collator and the run stops unless 1 or 2 label positions are
not -100.

Prints counts, loss numbers and times only, never example text or keys.
"""
import argparse
import json
import math
import os
import sys
import time

MAX_LEN, BATCH, ACCUM, LR, SEED, MAX_DROPPED = 4096, 4, 4, 2e-4, 3407, 0.02


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument('train')
    ap.add_argument('--base', default='unsloth/Qwen3.5-0.8B')
    ap.add_argument('--out', required=True)
    ap.add_argument('--max-steps', type=int, default=-1, help='cap the steps (smoke run)')
    ap.add_argument('--dry-run', action='store_true')
    a = ap.parse_args()

    rows = [json.loads(l) for l in open(a.train, encoding='utf-8') if l.strip()]
    os.makedirs(a.out, exist_ok=True)
    m = dict(base=a.base, base_revision=None, rows=len(rows), rows_dropped=None, dropped_share=None, steps=None,
             seed=SEED, final_loss=None, unsloth_version=None, transformers_version=None)

    if a.dry_run:
        m['rows_over_4096_chars'] = sum(len(r['prompt']) + len(r['completion']) > MAX_LEN for r in rows)
    else:
        from unsloth import FastLanguageModel  # lazy: unsloth must be imported before transformers/trl
        import transformers
        import unsloth
        from trl import SFTConfig, SFTTrainer
        from datasets import Dataset
        import torch

        t0 = time.time()
        model, tok = FastLanguageModel.from_pretrained(model_name=a.base, max_seq_length=MAX_LEN,
                                                     load_in_4bit=False, load_in_16bit=True)
        text_tok = getattr(tok, 'tokenizer', tok)  # the VL model may hand back a processor
        for r in rows[:50]:  # each answer word must add exactly one token to any prompt
            base = text_tok(r['prompt'])['input_ids']
            for word in (' stuck', ' progress'):
                ids = text_tok(r['prompt'] + word)['input_ids']
                if len(ids) != len(base) + 1 or ids[:len(base)] != base:
                    sys.exit('label is not one token: fall back to A/B')
        keep = [r for r in rows if len(text_tok(r['prompt'] + r['completion'])['input_ids']) <= MAX_LEN]
        m.update(rows_dropped=len(rows) - len(keep), dropped_share=(len(rows) - len(keep)) / max(len(rows), 1),
                 base_revision=getattr(model.config, '_commit_hash', None), unsloth_version=unsloth.__version__,
                 transformers_version=transformers.__version__)
        print(f"rows {len(rows)} dropped {m['rows_dropped']} share {m['dropped_share']:.4f}", flush=True)
        if m['dropped_share'] > MAX_DROPPED:
            sys.exit('stopped: more than 2% of rows are over 4096 tokens')
        model = FastLanguageModel.get_peft_model(
            model, r=16, lora_alpha=16, lora_dropout=0, bias='none', random_state=SEED,
            target_modules=['q_proj', 'k_proj', 'v_proj', 'o_proj', 'gate_proj', 'up_proj', 'down_proj'],
            use_gradient_checkpointing='unsloth')
        trainer = SFTTrainer(
            model=model, tokenizer=tok,
            train_dataset=Dataset.from_list([{'prompt': r['prompt'], 'completion': r['completion']} for r in keep]),
            args=SFTConfig(output_dir=os.path.join(a.out, 'trainer'), num_train_epochs=1, max_steps=a.max_steps,
                           per_device_train_batch_size=BATCH, gradient_accumulation_steps=ACCUM, learning_rate=LR,
                           max_length=MAX_LEN, completion_only_loss=True, optim='adamw_8bit', seed=SEED,
                           logging_steps=5, save_strategy='no', report_to='none', dataset_num_proc=1))
        first = trainer.get_train_dataloader().dataset[0]  # the tokenized first row, as the collator will see it
        labels = trainer.data_collator([first])['labels'][0]
        supervised = int((labels != -100).sum())
        print(f'first row: {supervised} supervised label positions', flush=True)
        if supervised not in (1, 2):
            sys.exit('stopped: the loss does not cover just the answer word (1, or 2 with the end token)')
        trainer.train()
        losses = [h['loss'] for h in trainer.state.log_history if 'loss' in h]
        m.update(steps=trainer.state.global_step, final_loss=losses[-1] if losses else None)
        model.save_pretrained(a.out)
        tok.save_pretrained(a.out)
        print(f"steps {m['steps']} final_loss {m['final_loss']} seconds {time.time() - t0:.0f} "
              f"peak_gpu_gb {torch.cuda.max_memory_allocated() / 2**30:.2f}", flush=True)

    if a.dry_run:
        m['steps'] = a.max_steps if a.max_steps > 0 else math.ceil(len(rows) / (BATCH * ACCUM))  # upper bound
    with open(os.path.join(a.out, 'manifest.json'), 'w') as f:
        json.dump(m, f, indent=1)
    print('manifest written', flush=True)


if __name__ == '__main__':
    main()

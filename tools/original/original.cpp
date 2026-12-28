// SPDX-FileCopyrightText: 2026 stringwright
// SPDX-License-Identifier: GPL-3.0-or-later

// The original decoder over a pack of clips: `dump` writes poses to compare with, `bench` times it.
#define NOMINMAX
#include <windows.h>
#include <acl/core/ansi_allocator.h>
#include <acl/core/compressed_tracks.h>
#include <acl/core/compressed_database.h>
#include <acl/decompression/decompress.h>
#include <acl/decompression/database/database.h>
#include <acl/decompression/database/null_database_streamer.h>
#include <algorithm>
#include <chrono>
#include <cstdio>
#include <cstring>
#include <string>
#include <vector>
using namespace acl;
struct db_settings : public default_database_settings { static constexpr compressed_tracks_version16 version_supported() { return compressed_tracks_version16::any; } };
struct tf_settings : public default_transform_decompression_settings {
	using database_settings_type = db_settings;
	static constexpr compressed_tracks_version16 version_supported() { return compressed_tracks_version16::any; }
#if defined(EVERY_FORMAT)
	// Left out otherwise, as the original is faster without them and no game measured has them.
	static constexpr bool is_rotation_format_supported(rotation_format8) { return true; }
	static constexpr bool is_translation_format_supported(vector_format8) { return true; }
	static constexpr bool is_scale_format_supported(vector_format8) { return true; }
#endif
};
struct sc_settings : public default_scalar_decompression_settings { static constexpr compressed_tracks_version16 version_supported() { return compressed_tracks_version16::any; } };
struct hs_settings : public default_hoyo_scalar_decompression_settings { using database_settings_type = db_settings; static constexpr compressed_tracks_version16 version_supported() { return compressed_tracks_version16::any; } static constexpr bool skip_initialize_safety_checks() { return true; } };
struct writer_t : public track_writer {
	float* at; uint32_t width = 1;
	RTM_FORCE_INLINE void RTM_SIMD_CALL write_rotation(uint32_t n, rtm::quatf_arg0 v) { rtm::quat_store(v, at + n * 10); }
	RTM_FORCE_INLINE void RTM_SIMD_CALL write_translation(uint32_t n, rtm::vector4f_arg0 v) { rtm::vector_store3(v, at + n * 10 + 4); }
	RTM_FORCE_INLINE void RTM_SIMD_CALL write_scale(uint32_t n, rtm::vector4f_arg0 v) { rtm::vector_store3(v, at + n * 10 + 7); }
	RTM_FORCE_INLINE void RTM_SIMD_CALL write_float1(uint32_t n, rtm::scalarf_arg0 v) { rtm::scalar_store(v, at + n); }
	RTM_FORCE_INLINE void RTM_SIMD_CALL write_float2(uint32_t n, rtm::vector4f_arg0 v) { rtm::vector_store2(v, at + n * 2); }
	RTM_FORCE_INLINE void RTM_SIMD_CALL write_float3(uint32_t n, rtm::vector4f_arg0 v) { rtm::vector_store3(v, at + n * 3); }
	RTM_FORCE_INLINE void RTM_SIMD_CALL write_float4(uint32_t n, rtm::vector4f_arg0 v) { rtm::vector_store(v, at + n * 4); }
	RTM_FORCE_INLINE void RTM_SIMD_CALL write_vector4(uint32_t n, rtm::vector4f_arg0 v) { rtm::vector_store(v, at + n * 4); }
};
struct clip_t { std::string name; uint8_t* part[4]; uint32_t size[4]; };
ansi_allocator heap;
using timer = std::chrono::steady_clock;

struct opened {
	const compressed_tracks* tf = nullptr; const compressed_tracks* sc = nullptr;
	database_context<db_settings> db; null_database_streamer* a = nullptr; null_database_streamer* b = nullptr;
	decompression_context<tf_settings> tfc; decompression_context<sc_settings> scc; decompression_context<hs_settings> hsc; bool hoyo = false;
	~opened() { db.reset(); delete a; delete b; }
	bool open(const clip_t& c) {
		error_result err;
		if (c.size[0]) tf = make_compressed_tracks(c.part[0], &err);
		if (c.size[1]) sc = make_compressed_tracks(c.part[1], &err);
		if ((c.size[0] && !tf) || (c.size[1] && !sc)) return false;
		const compressed_database* d = c.size[2] ? make_compressed_database(c.part[2], &err) : nullptr;
		if (d) {
			if (d->is_bulk_data_inline()) db.initialize(heap, *d);
			else {
				uint32_t m = d->get_bulk_data_size(quality_tier::medium_importance), l = d->get_bulk_data_size(quality_tier::lowest_importance);
				if (align_to(m, 4) + l > c.size[3]) return false;
				static uint8_t none[16]; const uint8_t* bulk = c.size[3] ? c.part[3] : none;
				a = new null_database_streamer(bulk, m); b = new null_database_streamer(m ? bulk + align_to(m, 4) : bulk, l);
				db.initialize(heap, *d, *a, *b); if (m) db.stream_in(quality_tier::medium_importance); if (l) db.stream_in(quality_tier::lowest_importance);
			}
		}
		if (tf) { bool ok = tf->has_database() && db.is_initialized() ? tfc.initialize(*tf, db) : tfc.initialize(*tf); if (!ok) return false; }
		if (sc) {
			hoyo = sc->get_version() == compressed_tracks_version16::vHoYo;
			bool ok = hoyo ? (sc->has_database() && db.is_initialized() ? hsc.initialize(*sc, db) : hsc.initialize(*sc)) : scc.initialize(*sc); if (!ok) return false;
		}
		return true;
	}
	void pose(float t, float* out, float* values) {
		writer_t w;
		if (tf) { w.at = out; tfc.seek(t, sample_rounding_policy::none); tfc.decompress_tracks(w); }
		if (sc) { w.at = values; if (hoyo) { hsc.seek(t, sample_rounding_policy::none); hsc.decompress_tracks(w); } else { scc.seek(t, sample_rounding_policy::none); scc.decompress_tracks(w); } }
	}
};
int main(int argc, char** argv) {
	std::string mode = argv[1]; FILE* f = fopen(argv[2], "rb"); fseek(f, 0, SEEK_END); size_t len = _ftelli64(f); fseek(f, 0, SEEK_SET);
	uint8_t* all = (uint8_t*)_aligned_malloc(len + 64, 64); fread(all, 1, len, f); fclose(f); memset(all + len, 0, 64);
	uint32_t count = *(uint32_t*)(all + 4); size_t at = 8; std::vector<clip_t> clips;
	for (uint32_t n = 0; n < count; ++n) { clip_t c; uint32_t head[5]; memcpy(head, all + at, 20); at += 20; c.name.assign((char*)all + at, head[4]); at += head[4]; for (int p = 0; p < 4; ++p) { at = (at + 15) & ~size_t(15); c.part[p] = all + at; c.size[p] = head[p]; at += head[p]; } clips.push_back(c); }
	std::vector<float> out(1 << 20), values(1 << 20);
	if (mode == "dump") {
		FILE* o = fopen(argv[3], "wb"); const float at_[] = { 0.0F, 0.13F, 0.29F, 0.5F, 0.61F, 0.77F, 0.93F, 1.0F }; int bad = 0;
		for (auto& c : clips) {
			auto x = std::make_unique<opened>(); uint32_t head[3] = { 0, 0, 0 };
			if (!x->open(c)) { ++bad; fwrite(head, 4, 3, o); continue; }
			const compressed_tracks* any = x->tf ? x->tf : x->sc; float duration = any->get_finite_duration(sample_looping_policy::clamp);
			head[0] = x->tf ? x->tf->get_num_tracks() * 10 : 0; head[1] = x->sc ? x->sc->get_num_tracks() * get_track_num_sample_elements(x->sc->get_track_type()) : 0; head[2] = 8; fwrite(head, 4, 3, o);
			for (float k : at_) { float t = duration * k; std::fill_n(out.data(), head[0], 0.0F); std::fill_n(values.data(), head[1], 0.0F); x->pose(t, out.data(), values.data()); fwrite(&t, 4, 1, o); fwrite(out.data(), 4, head[0], o); fwrite(values.data(), 4, head[1], o); }
		}
		fclose(o); printf("%zu clips, %d not opened\n", clips.size(), bad); return 0;
	}
	// every: each sample of the clip in order. play: 60 poses a second in order. seek: as many poses at scattered times. open: opening and one pose.
	std::vector<std::unique_ptr<opened>> open; uint64_t bones = 0;
	for (auto& c : clips) { auto x = std::make_unique<opened>(); if (x->open(c)) open.push_back(std::move(x)); }
	int passes = argc > 3 ? atoi(argv[3]) : 5; std::vector<double> times;
	for (int pass = 0; pass < passes; ++pass) {
		bones = 0; auto from = timer::now();
		if (mode == "open") { for (auto& c : clips) { opened x; if (x.open(c)) { x.pose(0.1F, out.data(), values.data()); bones += x.tf ? x.tf->get_num_tracks() : 0; } } }
		else for (auto& x : open) {
			const compressed_tracks* any = x->tf ? x->tf : x->sc; uint32_t samples = any->get_num_samples_per_track(); float rate = any->get_sample_rate(), duration = any->get_finite_duration(sample_looping_policy::clamp);
			uint32_t tracks = x->tf ? x->tf->get_num_tracks() : 0;
			if (mode == "every") for (uint32_t n = 0; n < samples; ++n) { x->pose(n / rate, out.data(), values.data()); bones += tracks; }
			else { uint32_t poses = std::max<uint32_t>(1, uint32_t(duration * 60.0F)); uint32_t seed = 1; for (uint32_t n = 0; n < poses; ++n) { float t = n / 60.0F; if (mode == "seek") { seed = seed * 1664525 + 1013904223; t = duration * (seed >> 8) / 16777216.0F; } x->pose(t, out.data(), values.data()); bones += tracks; } }
		}
		times.push_back(std::chrono::duration<double, std::milli>(timer::now() - from).count());
	}
	std::sort(times.begin(), times.end());
	printf("%s: median %.1f ms, least %.1f, most %.1f; %llu bones, %.2f ns a bone\n", mode.c_str(), times[times.size() / 2], times[0], times.back(), (unsigned long long)bones, times[times.size() / 2] * 1e6 / bones);
}
